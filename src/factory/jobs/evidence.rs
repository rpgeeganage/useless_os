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

pub(super) fn key(home: &Home, create: bool) -> Result<SigningKey, String> {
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

// Domain-separate service archives from verified source attestations.
pub(super) fn sign_service(home: &Home, digest: &str) -> Result<String, String> {
    let message = format!("useless.os/service-backup/{digest}");
    Ok(hex::encode(
        key(home, true)?.sign(message.as_bytes()).to_bytes(),
    ))
}

pub(super) fn verify_service(home: &Home, digest: &str, signature: &str) -> Result<(), String> {
    let message = format!("useless.os/service-backup/{digest}");
    let raw = hex::decode(signature).map_err(|_| "invalid_backup_signature")?;
    let sig = Signature::from_slice(&raw).map_err(|_| "invalid_backup_signature")?;
    key(home, false)?
        .verifying_key()
        .verify(message.as_bytes(), &sig)
        .map_err(|_| "invalid_backup_signature".into())
}

pub(super) fn public_key(home: &Home) -> Option<String> {
    key(home, false)
        .ok()
        .map(|signer| hex::encode(signer.verifying_key().as_bytes()))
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

fn patch(prefix: &str, inputs: &Sources, files: &Changes, executable: &[String]) -> String {
    let mut result = String::new();
    for (name, text) in files {
        let path = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        let old = inputs.get(name).and_then(|s| s.as_deref());
        result.push_str(&format!("diff --git a/{path} b/{path}\n"));
        let mode = if executable.contains(name) {
            "100755"
        } else {
            "100644"
        };
        let removed = text.is_none();
        let text = text.as_deref().unwrap_or_default();
        if removed {
            result.push_str(&format!("deleted file mode {mode}\n"));
            if old == Some("") {
                continue;
            }
        }
        if old.is_none() {
            result.push_str(&format!("new file mode {mode}\n"));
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
        let dst = if removed {
            "/dev/null".to_string()
        } else {
            format!("b/{path}")
        };
        result.push_str(&format!(
            "+++ {dst}\n@@ -{} +{} @@\n",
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
    #[serde(default)]
    pub executable: Vec<String>,
    sbom: Value,
    payload: String,
    signature: String,
    public_key: String,
}

impl Artifact {
    pub(super) fn snapshot(&self) -> Result<Value, String> {
        let signed: Value = serde_json::from_str(&self.payload).map_err(error)?;
        Ok(signed["snapshot"].clone())
    }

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
    let mut id = json!({"name":r["name"],"scope_sha256":hash(owner.as_bytes()),"submitted_ms":r["submitted_ms"],"request":job.fingerprint,
        "tool":r["tool"],"backend":r["backend"],"pipeline":r["pipeline"],"workflow_sha256":r["workflow_sha256"],
        "source_sha256":r["source_sha256"]});
    if let Some(isolation) = r.get("isolation") {
        id["isolation"] = isolation.clone();
    }
    id
}

pub(super) struct Change<'a> {
    pub inputs: &'a Sources,
    pub files: &'a Changes,
    pub executable: &'a [String],
    pub inventory: Value,
    pub snapshot: Value,
}

pub(super) fn store(
    home: &Home,
    bundle: &Bundle,
    job: &mut Job,
    spec: &Spec,
    change: Change<'_>,
) -> Result<(), String> {
    let Change {
        inputs,
        files,
        executable,
        inventory,
        snapshot,
    } = change;
    let executable = executable
        .iter()
        .filter(|s| files.contains_key(*s))
        .cloned()
        .collect::<Vec<_>>();
    let patch = patch(&spec.source.subdir, inputs, files, &executable);
    let mut components = files
        .iter()
        .filter_map(|(name, text)| {
            text.as_ref().map(|text|json!({
        "type":"file","name":name,"hashes":[{"alg":"SHA-256","content":hash(text.as_bytes())}]
    }))
        })
        .collect::<Vec<_>>();
    let dependencies = inventory["packages"]
        .as_array()
        .ok_or("invalid_inventory")?;
    for pkg in dependencies {
        components.push(json!({"type":"library","name":pkg[0],"version":pkg[1],
            "properties":[{"name":"useless.os:source","value":pkg[2]}]}));
    }
    let output = &inventory["output"];
    let sbom = json!({"bomFormat":"CycloneDX","specVersion":"1.6","version":1,
        "metadata":{"component":{"type":"file","name":output["name"],"hashes":[{"alg":"SHA-256","content":output["sha256"]}]}},
        "components":components,
        "properties":[{"name":"useless.os:inventory","value":"Declared dependencies and acceptance worker"},{"name":"useless.os:partial","value":inventory["partial"].to_string()}]});
    job.report["dependency_count"] = json!(dependencies.len());
    job.report["inventory_partial"] = inventory["partial"].clone();
    job.report["worker_sha256"] = output["sha256"].clone();
    let artifact_sha256 = hash(patch.as_bytes());
    let payload=json!({"kind":"useless.os/verified-change","job":identity(job),"source":spec.source,"snapshot":snapshot,"baseline":job.report["baseline"],
        "policy_sha256":bundle.policy_hash,"runtime_sha256":job.profile,"artifact_sha256":artifact_sha256,
        "executable":executable,"worker":output,"dependency_inputs":inventory["sources"],
        "files_sha256":hash(&serde_json::to_vec(files).map_err(error)?),
        "sbom_sha256":hash(sbom.to_string().as_bytes()),"passed":true,
        "quality":job.report["quality"],"attempt":job.report["attempt"],"coverage_percent":job.report["coverage_percent"],"review_votes":job.report["review_votes"],"steps":job.report["steps"]}).to_string();
    let signer = key(home, true)?;
    let record = Artifact {
        patch,
        files: files.clone(),
        executable,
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
        || signed["baseline"] != r["baseline"]
        || signed
            .get("executable")
            .map_or(!a.executable.is_empty(), |list| {
                list != &json!(a.executable)
            })
        || signed["worker"]["sha256"] != r["worker_sha256"]
        || signed["artifact_sha256"] != r["artifact_sha256"]
        || signed["artifact_sha256"] != hash(a.patch.as_bytes())
        || signed["files_sha256"] != hash(&serde_json::to_vec(&a.files).map_err(error)?)
        || signed["sbom_sha256"] != hash(a.sbom.to_string().as_bytes())
    {
        return Err("artifact_changed".into());
    }
    Ok(a)
}

pub(super) fn sign_payload(home: &Home, payload: &str) -> Result<(String, String), String> {
    let signer = key(home, true)?;
    Ok((
        hex::encode(signer.sign(payload.as_bytes()).to_bytes()),
        hex::encode(signer.verifying_key().to_bytes()),
    ))
}

#[cfg(test)]
pub(super) fn verify_payload(
    home: &Home,
    payload: &str,
    signature: &str,
    pinned: &str,
) -> Result<(), String> {
    let trusted = key(home, false)?.verifying_key();
    if hex::encode(trusted.to_bytes()) != pinned {
        return Err("invalid_signature".into());
    }
    let sig = Signature::from_slice(&hex::decode(signature).map_err(|_| "invalid_signature")?)
        .map_err(|_| "invalid_signature")?;
    trusted
        .verify(payload.as_bytes(), &sig)
        .map_err(|_| "invalid_signature".into())
}

// Domain-separate cached public baselines from receipts and service archives.
pub(super) fn sign_baseline(home: &Home, payload: &str) -> Result<String, String> {
    Ok(hex::encode(
        key(home, true)?
            .sign(format!("useless.os/baseline-cache/v1\n{payload}").as_bytes())
            .to_bytes(),
    ))
}

pub(super) fn verify_baseline(home: &Home, payload: &str, signature: &str) -> Result<(), String> {
    let raw = hex::decode(signature).map_err(|_| "invalid_signature")?;
    let sig = Signature::from_slice(&raw).map_err(|_| "invalid_signature")?;
    key(home, false)?
        .verifying_key()
        .verify(
            format!("useless.os/baseline-cache/v1\n{payload}").as_bytes(),
            &sig,
        )
        .map_err(|_| "invalid_signature".into())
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
