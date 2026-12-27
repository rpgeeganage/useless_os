//! Offline handoff for two authorized provisioning agents. Imported code
//! re-enters the target's verification pipeline and never installs a policy.
use super::*;
use ed25519_dalek::{Signature, Signer, VerifyingKey};
use std::io::{Read, Write};

const LIMIT: u64 = 9 * 1024 * 1024;
#[derive(clap::Subcommand)]
pub enum Package {
    /// Sign the active operator release. Include a logical backup only when a slot is specified.
    Export {
        program: String,
        file: PathBuf,
        #[arg(long)]
        slot: Option<u8>,
    },
    /// Verify the expected sender and package digest. Stage an optional backup in an empty slot.
    Import {
        program: String,
        file: PathBuf,
        #[arg(long)]
        trust: String,
        #[arg(long)]
        sha256: String,
        #[arg(long)]
        slot: Option<u8>,
    },
}

fn message(body: &Value) -> String {
    format!(
        "useless.os/application/{}",
        evidence::hash(body.to_string().as_bytes())
    )
}

fn verify(doc: &Value, trust: &str) -> Result<(), String> {
    let bad = "invalid_application_signature";
    let bytes = hex::decode(trust).map_err(|_| bad)?;
    let key = VerifyingKey::from_bytes(&bytes.try_into().map_err(|_| bad)?).map_err(|_| bad)?;
    let raw = hex::decode(doc["signature"].as_str().ok_or(bad)?).map_err(|_| bad)?;
    let signature = Signature::from_slice(&raw).map_err(|_| bad)?;
    key.verify_strict(message(&doc["body"]).as_bytes(), &signature)
        .map_err(|_| bad.to_string())
}

impl Package {
    pub fn run(self, runtime: &crate::runtime::Runtime) -> Result<String, String> {
        let home = &runtime.home;
        let bundle = runtime.current_bundle().map_err(error)?;
        let dir = &crate::factory::directory(home)?;
        let name = match &self {
            Self::Export { program, .. } | Self::Import { program, .. } => program,
        };
        let (p, digest) = Program::load(home, name)?;
        let home = &p.isolation.scope(home);
        for tool in ["factory.artifacts", "factory.negotiate", "factory.rollout"] {
            guard(home, &bundle, tool)?;
        }
        let pin = p.identity(home, &digest)?;
        let _lease = lease(&dir.join("admission.lock"))?.ok_or("factory_busy")?;
        for id in records(dir, "pending")? {
            if read(&file(dir, "operations", &id)?)?["program"] == *name {
                return Err("pending_operation".into());
            }
        }
        let r = read(&file(dir, "releases", name)?)?;
        let mut sources = json!({});
        for k in &p.pipelines {
            let (spec, workflow, _) = workflow::definition(home, k)?;
            sources[k] = json!({"workflow":workflow,"source":spec.source.archive_sha256.as_ref().ok_or("archive_pin_required")?});
        }
        let contract = json!({"program":name,"sources":sources,"isolation":p.isolation});
        match &self {
            Self::Export { file, slot, .. } => {
                if r["current"].is_null()
                    || !r["candidate"].is_null()
                    || r["health"] == "failed"
                    || r["pin"] != pin
                    || r["policy"] != bundle.policy_hash
                {
                    return Err("stable_release_required".into());
                }
                let mut changes = json!({});
                for k in &p.pipelines {
                    let job = Job::inspect(&super::file(
                        dir,
                        "jobs",
                        r["current"][k].as_str().ok_or("missing_change")?,
                    )?)?;
                    let a = evidence::verified(home, &job)?;
                    if job.report["workflow_sha256"] != sources[k]["workflow"]
                        || job.report["source_sha256"] != sources[k]["source"]
                        || job.report["pipeline"] != *k
                    {
                        return Err("workflow_changed".into());
                    }
                    changes[k] = json!(a.files);
                }
                let backup = if let Some(slot) = slot {
                    let spec = p.service.as_ref().ok_or("service_disabled")?;
                    Some(spec.portable_backup(home, dir, name, *slot)?)
                } else {
                    None
                };
                let body = json!({"contract":contract,"changes":changes,"backup":backup,"environment":p.environment,
                    "service":p.service.as_ref().map(service::Service::summary),"created_ms":now()});
                let key = evidence::key(home, false)?;
                let sig = key.sign(message(&body).as_bytes());
                let data = json!({"body":body,"signature":hex::encode(sig.to_bytes())}).to_string();
                if data.len() as u64 > LIMIT {
                    return Err("application_too_large".into());
                }
                let mut tmp = tempfile::NamedTempFile::new_in(file.parent().ok_or("invalid_path")?)
                    .map_err(error)?;
                tmp.write_all(data.as_bytes()).map_err(error)?;
                tmp.as_file().sync_all().map_err(error)?;
                tmp.persist_noclobber(file)
                    .map_err(|_| "cannot_create_package")?;
                Ok(json!({"sha256":evidence::hash(data.as_bytes()),"sender":hex::encode(key.verifying_key().as_bytes()),"program":name,"state":slot.is_some()}).to_string())
            }
            Self::Import {
                file,
                trust,
                sha256,
                slot,
                ..
            } => {
                guard(home, &bundle, "factory.objective")?;
                if !r["current"].is_null() {
                    return Err("empty_target_required".into());
                }
                let mut bytes = vec![];
                fs::File::open(file)
                    .map_err(error)?
                    .take(LIMIT + 1)
                    .read_to_end(&mut bytes)
                    .map_err(error)?;
                if bytes.len() as u64 > LIMIT || *sha256 != evidence::hash(&bytes) {
                    return Err("package_digest_changed".into());
                }
                let doc: Value = serde_json::from_slice(&bytes).map_err(|_| "invalid_package")?;
                verify(&doc, trust)?;
                let body = &doc["body"];
                if body["contract"] != contract {
                    return Err("application_contract_changed".into());
                }
                let proposal = json!({"program":name,"isolation":p.isolation,"program_sha256":pin,"files":body["changes"],
                    "goal":"Rebuild the approved portable application and repeat independent checks","deploy":false});
                if proposal.to_string().len() > 16384 {
                    return Err("proposal_too_large".into());
                }
                let req: RequestData =
                    serde_json::from_value(proposal.clone()).map_err(|_| "invalid_package")?;
                req.validate("factory.objective", &p, &pin)?;
                let backup = match (slot, body["backup"].is_null()) {
                    (None, true) => None,
                    (Some(slot), false) => {
                        Some(p.service.as_ref().ok_or("service_disabled")?.stage_backup(
                            home,
                            dir,
                            name,
                            *slot,
                            &body["backup"],
                        )?)
                    }
                    _ => return Err("state_slot_mismatch".into()),
                };
                Ok(json!({"proposal":proposal,"backup":backup,"active":false,"next":"factory.objective"}).to_string())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_other_senders_or_modified_state() {
        let key = ed25519_dalek::SigningKey::generate(&mut rand::rngs::OsRng);
        let sender = hex::encode(key.verifying_key().as_bytes());
        let body = json!({"changes":{},"backup":{"total":1}});
        let mut doc = json!({"body":body,"signature":hex::encode(key.sign(message(&body).as_bytes()).to_bytes())});
        verify(&doc, &sender).unwrap();
        assert!(verify(&doc, &"00".repeat(32)).is_err());
        doc["body"]["backup"]["total"] = json!(2);
        assert!(verify(&doc, &sender).is_err());
    }
}
