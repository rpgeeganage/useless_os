//! Verify a private change packet without contacting the device or executing any of its content.
use ed25519_dalek::{Signature, VerifyingKey};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, io::Read, process::ExitCode};

fn hash(bytes: impl AsRef<[u8]>) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn verify(packet: &Value, job: &str, pinned: &str) -> Result<Value, &'static str> {
    let manifest = &packet["manifest"];
    let mut key = [0u8; 32];
    hex::decode_to_slice(pinned, &mut key).map_err(|_| "expected a trusted hex public key")?;
    let key = VerifyingKey::from_bytes(&key).map_err(|_| "invalid public key")?;
    if manifest["algorithm"] != "Ed25519" || manifest["public_key"] != hex::encode(key.as_bytes()) {
        return Err("unexpected signer");
    }
    let payload = manifest["payload"].as_str().ok_or("missing payload")?;
    let bytes = hex::decode(manifest["signature"].as_str().ok_or("missing signature")?)
        .map_err(|_| "invalid signature encoding")?;
    let signature = Signature::from_slice(&bytes).map_err(|_| "invalid signature")?;
    key.verify_strict(payload.as_bytes(), &signature)
        .map_err(|_| "signature mismatch")?;
    let signed: Value = serde_json::from_str(payload).map_err(|_| "invalid payload")?;
    let id = &signed["job"];
    if job.is_empty()
        || signed["kind"] != "useless.os/verified-change"
        || signed["passed"] != true
        || id["name"] != job
        || !matches!(
            id["tool"].as_str(),
            Some("factory.execute" | "factory.event")
        )
    {
        return Err("unexpected job or verification result");
    }
    let patch = &packet["patch"];
    let digest = hash(patch["patch"].as_str().ok_or("missing patch")?);
    if signed["artifact_sha256"] != digest || patch["artifact_sha256"] != digest {
        return Err("patch mismatch");
    }
    // Match the device's ordered file map and JSON representation of the inventory.
    let files: BTreeMap<String, Option<String>> =
        serde_json::from_value(packet["files"].clone()).map_err(|_| "invalid file map")?;
    if signed["files_sha256"] != hash(serde_json::to_vec(&files).map_err(|_| "invalid files")?) {
        return Err("file map mismatch");
    }
    let bom = &packet["sbom"];
    let worker = &bom["metadata"]["component"]["hashes"][0];
    if bom["bomFormat"] != "CycloneDX"
        || signed["sbom_sha256"] != hash(bom.to_string())
        || worker["alg"] != "SHA-256"
        || !worker["content"].is_string()
        || signed["worker"]["sha256"] != worker["content"]
    {
        return Err("inventory or worker mismatch");
    }
    Ok(
        json!({"job": job, "pipeline":id["pipeline"], "tool":id["tool"], "backend":id["backend"], "isolation":id["isolation"], "scope_sha256":id["scope_sha256"],
        "submitted_ms":id["submitted_ms"], "request":id["request"], "source_sha256":id["source_sha256"],
        "workflow_sha256":id["workflow_sha256"], "artifact_sha256":digest, "worker_sha256":worker["content"],
        "files_sha256":signed["files_sha256"], "sbom_sha256":signed["sbom_sha256"], "signature_verified":true}),
    )
}

fn run() -> Result<Value, &'static str> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let [job, pinned] = &args[..] else {
        return Err("usage: verify_factory JOB TRUSTED_PUBLIC_KEY_HEX < packet.json");
    };
    const LIMIT: u64 = 4 * 1024 * 1024;
    let mut raw = Vec::new();
    std::io::stdin()
        .take(LIMIT + 1)
        .read_to_end(&mut raw)
        .map_err(|_| "cannot read evidence")?;
    if raw.len() as u64 > LIMIT {
        return Err("oversized evidence");
    }
    let packet = serde_json::from_slice(&raw).map_err(|_| "invalid evidence")?;
    verify(&packet, job, pinned)
}

fn main() -> ExitCode {
    match run() {
        Ok(v) => {
            println!("{v}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    #[test]
    fn rejects_wrong_identity_or_modified_artifacts() {
        let signer = SigningKey::from_bytes(&[4; 32]);
        let key = hex::encode(signer.verifying_key().as_bytes());
        let files = json!({"a":null, "b":"résumé\n"});
        let sbom = json!({"bomFormat":"CycloneDX","metadata":{"component":{"hashes":[{"alg":"SHA-256","content":hash("worker")}]}}});
        let payload = json!({"kind":"useless.os/verified-change","passed":true,
            "job":{"name":"demo","tool":"factory.execute"}, "artifact_sha256":hash("patch"),
            "worker":{"sha256":hash("worker")},"files_sha256":hash(files.to_string()),"sbom_sha256":hash(sbom.to_string())}).to_string();
        let packet = json!({"manifest":{"algorithm":"Ed25519","payload":payload,"public_key":key,
            "signature":hex::encode(signer.sign(payload.as_bytes()).to_bytes())},
            "files":files, "sbom":sbom, "patch":{"patch":"patch","artifact_sha256":hash("patch")}});
        assert!(verify(&packet, "demo", &key).is_ok());
        assert!(verify(&packet, "other", &key).is_err());
        assert!(verify(&packet, "demo", &hex::encode([1; 32])).is_err());
        for pointer in [
            "/manifest/payload",
            "/manifest/signature",
            "/patch/patch",
            "/patch/artifact_sha256",
            "/files/b",
            "/sbom/metadata",
        ] {
            let mut altered = packet.clone();
            *altered.pointer_mut(pointer).unwrap() = json!("changed");
            assert!(verify(&altered, "demo", &key).is_err(), "{pointer}");
        }
    }
}
