//! Explicitly leased inline workspaces. The engine's own PID 1 deadline
//! also runs while the CLI is offline. An interrupted lease cannot be reused.
use super::*;
use crate::factory::{jobs, Isolation};

#[derive(Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub(in crate::factory) enum Session {
    Open { ttl_seconds: u64, max_runs: u8 },
    Attach { id: String },
}

#[derive(Serialize, Deserialize)]
pub(super) struct Lease {
    expires_ms: u64,
    remaining: u8,
    isolation: Isolation,
    busy: bool,
}

impl Session {
    pub(in crate::factory) fn validate(&self, home: &Home) -> Result<(), String> {
        let cfg = config(home)?;
        if !cfg.sessions || cfg.backend.is_openshell() {
            return Err("sessions_disabled".into());
        }
        match self {
            Self::Open {
                ttl_seconds,
                max_runs,
            } if (10..=900).contains(ttl_seconds) && (2..=8).contains(max_runs) => Ok(()),
            Self::Attach { id } if jobs::reserved(id) => Ok(()),
            _ => Err("invalid_session_budget_or_id".into()),
        }
    }
    pub(in crate::factory) fn open(
        &self,
        home: &Home,
        dir: &Path,
        name: &str,
        profile: &str,
    ) -> Result<Value, String> {
        self.validate(home)?;
        let cfg = config(home)?;
        if cfg.fingerprint()? != profile {
            return Err("runtime_changed".into());
        }
        let Self::Open {
            ttl_seconds,
            max_runs,
        } = self
        else {
            return Err("session_id_required".into());
        };
        let lease = Lease {
            expires_ms: jobs::now() + ttl_seconds * 1000,
            remaining: max_runs - 1,
            isolation: home.factory_isolation,
            busy: true,
        };
        create(dir, &state_path(dir, name)?, name, &cfg, Some(lease))
    }
    pub(in crate::factory) fn attach(
        &self,
        home: &Home,
        dir: &Path,
        profile: &str,
    ) -> Result<String, String> {
        self.validate(home)?;
        let Self::Attach { id } = self else {
            return Err("session_id_required".into());
        };
        let path = state_path(dir, id)?;
        let mut env = read(&path)?;
        if env.config != profile {
            return Err("runtime_changed".into());
        }
        let lease = env.session.as_ref().ok_or("session_missing")?;
        if lease.isolation != home.factory_isolation {
            return Err("isolation_mismatch".into());
        }
        if lease.busy
            || lease.expires_ms <= jobs::now()
            || lease.remaining == 0
            || env.phase != Phase::Empty
        {
            return Err("session_unavailable".into());
        }
        env.verify(&config(home)?)?;
        let lease = env.session.as_mut().ok_or("session_missing")?;
        lease.remaining -= 1;
        lease.busy = true;
        env.save(&path)?;
        Ok(id.clone())
    }
}

impl Lease {
    pub(super) fn seconds(&self) -> Result<u64, String> {
        let seconds = self.expires_ms.saturating_sub(jobs::now()) / 1000;
        if !(1..=900).contains(&seconds) {
            return Err("session_expired".into());
        }
        Ok(seconds)
    }
    pub(super) fn summary(&self, name: &str) -> Value {
        json!({"id":name,"expires_ms":self.expires_ms,"remaining":self.remaining,"isolation":self.isolation,
               "cpu_limit":1,"memory_mib":512,"workspace_mib":128,"pids_limit":96,"busy":self.busy})
    }
}

pub(in crate::factory) fn retain(
    home: &Home,
    dir: &Path,
    name: &str,
) -> Result<Option<Value>, String> {
    let path = state_path(dir, name)?;
    let mut env = read(&path)?;
    env.verify(&config(home)?)?;
    let lease = env.session.as_mut().ok_or("session_missing")?;
    if lease.remaining == 0 || lease.expires_ms <= jobs::now() + 1000 {
        return Ok(None);
    }
    lease.busy = false;
    let info = lease.summary(name);
    env.save(&path)?;
    Ok(Some(info))
}

// Only under the device lifecycle lock or the owning enrollment's job lane.
pub(in crate::factory) fn reap(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension().is_none_or(|ext| ext != "box") {
            continue;
        }
        let Some(name) = p
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| jobs::reserved(s))
        else {
            continue;
        };
        let Ok(path) = state_path(dir, name) else {
            continue;
        };
        let Ok(env) = read(&path) else { continue };
        if env
            .session
            .as_ref()
            .is_some_and(|l| l.expires_ms <= jobs::now())
        {
            let _ = remove(dir, &path, name, env);
        }
    }
}
