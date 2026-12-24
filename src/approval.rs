use crate::state::Home;
use serde::{Deserialize, Serialize};
use std::fs;
use std::sync::Mutex;
use std::time::Duration;

const TTL: Duration = Duration::from_secs(120);
static CLAIM_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Pending {
    pub id: String,
    pub request_id: String,
    pub actor: String,
    pub action: String,
    pub package: String,
    pub archive: String,
    pub version: String,
    pub policy_hash: String,
    pub expires_ms: u64,
    pub status: String,
}

pub fn now_ms(home: &Home) -> u64 {
    home.now_ms()
}

fn pending_path(home: &Home) -> std::path::PathBuf {
    home.root.join("pending").join("pkg.json")
}

pub fn create(
    home: &Home,
    request_id: &str,
    actor: &str,
    package: &str,
    archive: &str,
    version: &str,
    policy_hash: &str,
) -> Result<Pending, String> {
    let name = crate::pkg::normalize_name(package)?;
    let record = Pending {
        id: format!("pend-{}", hex::encode(rand::random::<[u8; 8]>())),
        request_id: request_id.into(),
        actor: actor.into(),
        action: "pkg.install".into(),
        package: name,
        archive: archive.into(),
        version: version.into(),
        policy_hash: policy_hash.into(),
        expires_ms: now_ms(home) + TTL.as_millis() as u64,
        status: "pending".into(),
    };
    save(home, &record)?;
    Ok(record)
}

pub fn inspect(home: &Home) -> Result<Pending, String> {
    let record = load(home)?;
    if record.status != "pending" {
        return Err("no pending decision".into());
    }
    if now_ms(home) > record.expires_ms {
        return Err("pending decision expired".into());
    }
    Ok(record)
}

pub fn refuse(home: &Home, id: &str) -> Result<Pending, String> {
    let mut record = load(home)?;
    if record.id != id {
        return Err("pending id does not match".into());
    }
    record.status = "refused".into();
    save(home, &record)?;
    Ok(record)
}

pub fn claim(
    home: &Home,
    id: &str,
    actor: &str,
    version: &str,
    policy_hash: &str,
) -> Result<Pending, String> {
    let _guard = CLAIM_LOCK.lock().map_err(|err| err.to_string())?;
    let mut record = load(home)?;
    if record.id != id {
        return Err("pending id does not match".into());
    }
    if record.status != "pending" {
        return Err("pending decision is not claimable".into());
    }
    if now_ms(home) > record.expires_ms {
        record.status = "expired".into();
        let _ = save(home, &record);
        return Err("pending decision expired".into());
    }
    if record.actor != actor {
        return Err("pending actor does not match".into());
    }
    if record.version != version {
        return Err("pending version changed".into());
    }
    if record.policy_hash != policy_hash {
        return Err("pending policy changed".into());
    }
    record.status = "claimed".into();
    save(home, &record)?;
    Ok(record)
}

pub fn invalidate_restart(home: &Home) -> Result<(), String> {
    if let Ok(mut record) = load(home) {
        if record.status == "pending" {
            record.status = "stale".into();
            save(home, &record)?;
        }
    }
    Ok(())
}

fn load(home: &Home) -> Result<Pending, String> {
    let path = pending_path(home);
    if !path.exists() {
        return Err("no pending decision".into());
    }
    let raw = fs::read_to_string(path).map_err(|err| err.to_string())?;
    serde_json::from_str(&raw).map_err(|_| "pending decision is unreadable".to_string())
}

fn save(home: &Home, record: &Pending) -> Result<(), String> {
    let path = pending_path(home);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    crate::state::write_atomic(
        &path,
        &serde_json::to_string_pretty(record).map_err(|err| err.to_string())?,
    )
    .map_err(|err| err.to_string())
}
