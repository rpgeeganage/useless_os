//! Persist only an accepted source change. Attestations have a dedicated
//! device key, independent of the key used for signing the OS policy.
use super::{
    error,
    managed::workspace::{Changes, Sources},
    workflow::{device_file, Spec},
    Job,
};
use crate::{
    bundle::Bundle,
    caller, paths,
    state::{write_private, Home},
};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier};
use rand::rngs::OsRng;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{io::Write, path::Path};

pub(super) fn hash(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn key(home: &Home, create: bool) -> Result<SigningKey, String> {
    let relative = "factory/provenance.key";
    let path = paths::confined_join(&home.root, Path::new(relative))?;
    if create && !path.try_exists().map_err(error)? {
        let mut file = tempfile::NamedTempFile::new_in(path.parent().ok_or("missing_factory")?)
            .map_err(error)?;
        file.write_all(&SigningKey::generate(&mut OsRng).to_bytes())
            .map_err(error)?;
        file.as_file().sync_all().map_err(error)?;
        if let Err(e) = file.persist_noclobber(&path) {
            if e.error.kind() != std::io::ErrorKind::AlreadyExists {
                return Err("signer_unavailable".into());
            }
        }
    }
    let bytes = device_file(home, relative, 32)?;
    Ok(SigningKey::from_bytes(
        &bytes.try_into().map_err(|_| "invalid_signer")?,
    ))
}

fn lines(out: &mut String, sign: char, text: &str) {
    for line in text.split_inclusive('\n') {
        out.push(sign);
        out.push_str(line);
        if !line.ends_with('\n') {
            out.push_str("\n\\ No newline at end of file\n");
        }
    }
}

fn patch(prefix: &str, inputs: &Sources, files: &Changes) -> String {
    let mut result = String::new();
    for (name, text) in files {
        let path = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        let old = inputs.get(name).and_then(|s| s.as_deref());
        result.push_str(&format!("diff --git a/{path} b/{path}\n"));
        if old.is_none() {
            result.push_str("new file mode 100644\n");
            if text.is_empty() {
                continue;
            }
            result.push_str("--- /dev/null\n");
        } else {
            result.push_str(&format!("--- a/{path}\n"));
        }
        let before = old.unwrap_or_default();
        let range = |value: &str| {
            if value.is_empty() {
                "0,0".into()
            } else {
                format!("1,{}", value.lines().count())
            }
        };
        result.push_str(&format!(
            "+++ b/{path}\n@@ -{} +{} @@\n",
            range(before),
            range(text)
        ));
        lines(&mut result, '-', before);
        lines(&mut result, '+', text);
    }
    result
}

#[derive(Serialize, Deserialize)]
pub(super) struct Artifact {
    pub patch: String,
    pub files: Changes,
    sbom: Value,
    payload: String,
    signature: String,
    public_key: String,
}

impl Artifact {
    pub fn read(&self, part: &str) -> Result<Value, String> {
        match part {
            "" | "manifest" => Ok(
                json!({"algorithm":"Ed25519","payload":self.payload,"signature":self.signature,"public_key":self.public_key}),
            ),
            "files" => Ok(json!(self.files)),
            "patch" => {
                Ok(json!({"patch":self.patch,"artifact_sha256":hash(self.patch.as_bytes())}))
            }
            "sbom" => Ok(self.sbom.clone()),
            _ => Err("unknown_artifact".into()),
        }
    }
}

fn identity(job: &Job) -> Value {
    let r = &job.report;
    let owner = caller::current_caller().unwrap_or_else(|| "operator".into());
    json!({"name":r["name"],"scope_sha256":hash(owner.as_bytes()),"submitted_ms":r["submitted_ms"],"request":job.fingerprint,
        "tool":r["tool"],"backend":r["backend"],"pipeline":r["pipeline"],"workflow_sha256":r["workflow_sha256"],
        "source_sha256":r["source_sha256"]})
}

pub(super) fn store(
    home: &Home,
    bundle: &Bundle,
    job: &mut Job,
    spec: &Spec,
    inputs: &Sources,
    files: &Changes,
) -> Result<(), String> {
    let patch = patch(&spec.source.subdir, inputs, files);
    let components=files.iter().map(|(name,text)|json!({
        "type":"file","name":name,"hashes":[{"alg":"SHA-256","content":hash(text.as_bytes())}]
    })).collect::<Vec<_>>();
    let sbom =
        json!({"bomFormat":"CycloneDX","specVersion":"1.6","version":1,"components":components});
    let artifact_sha256 = hash(patch.as_bytes());
    let payload=json!({"kind":"useless.os/verified-change","job":identity(job),"source":spec.source,
        "policy_sha256":bundle.policy_hash,"runtime_sha256":job.profile,"artifact_sha256":artifact_sha256,
        "files_sha256":hash(&serde_json::to_vec(files).map_err(error)?),
        "sbom_sha256":hash(sbom.to_string().as_bytes()),"passed":true,
        "attempt":job.report["attempt"],"steps":job.report["steps"]}).to_string();
    let signer = key(home, true)?;
    let record = Artifact {
        patch,
        files: files.clone(),
        sbom,
        signature: hex::encode(signer.sign(payload.as_bytes()).to_bytes()),
        public_key: hex::encode(signer.verifying_key().to_bytes()),
        payload,
    };
    write_private(
        &job.path.with_extension("artifact"),
        &serde_json::to_string(&record).map_err(error)?,
    )
    .map_err(error)?;
    job.report["artifact_sha256"] = json!(artifact_sha256);
    job.report["artifacts"] = json!(["manifest", "patch", "files", "sbom"]);
    Ok(())
}

pub(super) fn verified(home: &Home, job: &Job) -> Result<Artifact, String> {
    let r = &job.report;
    if r["status"] != "completed"
        || r["verified"] != true
        || r["cleanup"] != "clear"
        || r["verification"] != "passed"
    {
        return Err("verified_job_required".into());
    }
    let file = job.path.with_extension("artifact");
    let raw = device_file(
        home,
        file.strip_prefix(&home.root)
            .map_err(error)?
            .to_str()
            .ok_or("invalid_path")?,
        512 * 1024,
    )?;
    let a: Artifact = serde_json::from_slice(&raw).map_err(|_| "invalid_artifact")?;
    let trusted = key(home, false)?.verifying_key();
    let sig = Signature::from_slice(&hex::decode(&a.signature).map_err(error)?).map_err(error)?;
    trusted
        .verify(a.payload.as_bytes(), &sig)
        .map_err(|_| "invalid_signature")?;
    let signed: Value = serde_json::from_str(&a.payload).map_err(error)?;
    if a.public_key != hex::encode(trusted.to_bytes())
        || signed["job"] != identity(job)
        || signed["artifact_sha256"] != r["artifact_sha256"]
        || signed["artifact_sha256"] != hash(a.patch.as_bytes())
        || signed["files_sha256"] != hash(&serde_json::to_vec(&a.files).map_err(error)?)
        || signed["sbom_sha256"] != hash(a.sbom.to_string().as_bytes())
    {
        return Err("artifact_changed".into());
    }
    Ok(a)
}

pub(super) fn check_publication(home: &Home, bundle: &Bundle, a: &Artifact) -> Result<(), String> {
    let signed: Value = serde_json::from_str(&a.payload).map_err(error)?;
    if signed["policy_sha256"] != bundle.policy_hash
        || signed["runtime_sha256"] != super::managed::profile(home)?.1
    {
        return Err("policy_or_runtime_changed".into());
    }
    Ok(())
}
