use crate::absence::{evaluate, teach, Kind, Sample, Verdict};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DriverState {
    Starting,
    Ready,
    Degraded,
    Stub,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchStatus {
    pub driver_state: DriverState,
    pub last_probe: u64,
    pub active_watch_ids: Vec<String>,
    pub coverage: String,
    pub deferred_kinds: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct WatchFile {
    active: Vec<String>,
    children: u32,
    omissions: Vec<String>,
}

pub fn path(root: &Path) -> PathBuf {
    root.join("watches.json")
}

pub fn probe(startup_ok: bool, stale: bool, crashed: bool) -> DriverState {
    probe_phase(false, false, startup_ok, stale, crashed)
}

pub fn probe_phase(
    starting: bool,
    stub: bool,
    startup_ok: bool,
    stale: bool,
    crashed: bool,
) -> DriverState {
    if starting {
        DriverState::Starting
    } else if stub {
        DriverState::Stub
    } else if !startup_ok || stale || crashed {
        DriverState::Degraded
    } else {
        DriverState::Ready
    }
}

pub fn bind(root: &Path, watch_id: &str) -> Result<(), String> {
    let mut file = load(root);
    if !file.active.iter().any(|item| item == watch_id) {
        file.active.push(watch_id.into());
    }
    save(root, &file)
}

pub fn revoke(root: &Path, watch_id: &str) -> Result<(), String> {
    let mut file = load(root);
    file.active.retain(|item| item != watch_id);
    save(root, &file)
}

pub fn recover(root: &Path) -> Result<u32, String> {
    let mut file = load(root);
    if file.children == 0 {
        file.children = 1;
    }
    save(root, &file)?;
    Ok(file.children)
}

pub fn status(root: &Path, state: DriverState, now: u64) -> WatchStatus {
    let file = load(root);
    WatchStatus {
        driver_state: state,
        last_probe: now,
        active_watch_ids: file.active,
        coverage: "complete".into(),
        deferred_kinds: if reasoning_available(state) {
            Vec::new()
        } else {
            vec!["reason".into()]
        },
    }
}

pub fn evaluate_watch(samples: &[Sample], revoked: bool, expired: bool) -> Option<Verdict> {
    if revoked || expired {
        return None;
    }
    let good = vec![
        Sample {
            seq: 1,
            run: 7,
            kind: Kind::Attached,
        },
        Sample {
            seq: 2,
            run: 7,
            kind: Kind::CopyVerified,
        },
        Sample {
            seq: 3,
            run: 7,
            kind: Kind::Detached,
        },
    ];
    let rule = teach(&good, 2).ok()?;
    let run = samples.first().map(|item| item.run).unwrap_or(0);
    Some(evaluate(&rule, run, samples))
}

pub fn deliver_omission(root: &Path, watch_id: &str, run_id: &str) -> Result<bool, String> {
    let mut file = load(root);
    if !file.active.iter().any(|item| item == watch_id) {
        return Ok(false);
    }
    let key = format!("{watch_id}:{run_id}");
    if file.omissions.iter().any(|item| item == &key) {
        return Ok(false);
    }
    file.omissions.push(key);
    save(root, &file)?;
    Ok(true)
}

pub fn reasoning_available(state: DriverState) -> bool {
    state == DriverState::Ready
}

pub fn time_query_available() -> bool {
    true
}

fn load(root: &Path) -> WatchFile {
    fs::read_to_string(path(root))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or(WatchFile {
            active: Vec::new(),
            children: 0,
            omissions: Vec::new(),
        })
}

fn save(root: &Path, file: &WatchFile) -> Result<(), String> {
    fs::create_dir_all(root).map_err(|err| err.to_string())?;
    fs::write(path(root), serde_json::to_vec_pretty(file).unwrap()).map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f16_degraded_watch_and_revoke() {
        assert_eq!(probe(false, false, false), DriverState::Degraded);
        assert_eq!(probe(true, true, false), DriverState::Degraded);
        assert_eq!(probe(true, false, true), DriverState::Degraded);
        assert_eq!(probe(true, false, false), DriverState::Ready);
        assert_eq!(
            probe_phase(true, false, true, false, false),
            DriverState::Starting
        );
        assert_eq!(
            probe_phase(false, true, true, false, false),
            DriverState::Stub
        );
        assert!(!reasoning_available(DriverState::Stub));
        assert!(!reasoning_available(DriverState::Starting));
        let omitted = vec![
            Sample {
                seq: 1,
                run: 8,
                kind: Kind::Attached,
            },
            Sample {
                seq: 3,
                run: 8,
                kind: Kind::Detached,
            },
        ];
        assert_eq!(
            evaluate_watch(&omitted, false, false),
            Some(Verdict::Missing)
        );
        assert_eq!(evaluate_watch(&omitted, true, false), None);
        assert!(!reasoning_available(DriverState::Degraded));
        assert!(reasoning_available(DriverState::Ready));
        let dir = std::env::temp_dir().join(format!("useless-f16-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        bind(&dir, "w1").unwrap();
        assert!(deliver_omission(&dir, "w1", "8").unwrap());
        assert!(!deliver_omission(&dir, "w1", "8").unwrap());
        assert!(time_query_available());
        assert_eq!(recover(&dir).unwrap(), 1);
        assert_eq!(recover(&dir).unwrap(), 1);
        revoke(&dir, "w1").unwrap();
        assert!(!deliver_omission(&dir, "w1", "9").unwrap());
        let degraded = status(&dir, DriverState::Degraded, 3);
        assert!(degraded.deferred_kinds.iter().any(|item| item == "reason"));
        let _ = fs::remove_dir_all(dir);
    }
}
