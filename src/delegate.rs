use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

static APPLY: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Decision {
    pub decision_id: String,
    pub caller: String,
    pub preview_id: String,
    pub content_id: String,
    pub status: String,
    pub policy_version: u32,
}

pub fn path(root: &Path) -> PathBuf {
    root.join("decisions.json")
}

pub fn submit(
    root: &Path,
    caller: &str,
    preview_id: &str,
    content_id: &str,
    grant_caller: Option<&str>,
    reserved: bool,
    now: u64,
    expiry: u64,
) -> Result<Decision, String> {
    submit_to(
        root,
        caller,
        preview_id,
        content_id,
        "report.txt",
        grant_caller,
        reserved,
        now,
        expiry,
    )
}

pub fn submit_to(
    root: &Path,
    caller: &str,
    preview_id: &str,
    content_id: &str,
    target: &str,
    grant_caller: Option<&str>,
    reserved: bool,
    now: u64,
    expiry: u64,
) -> Result<Decision, String> {
    if target != "report.txt" {
        return persist(root, done(caller, preview_id, content_id, "stale", 1));
    }
    submit_as(
        root,
        caller,
        caller,
        preview_id,
        content_id,
        grant_caller,
        reserved,
        now,
        expiry,
        None,
        false,
        1,
        1,
    )
}

pub fn submit_as(
    root: &Path,
    caller: &str,
    intended: &str,
    preview_id: &str,
    content_id: &str,
    grant_caller: Option<&str>,
    reserved: bool,
    now: u64,
    expiry: u64,
    expected_content: Option<&str>,
    crash: bool,
    policy_version: u32,
    current_policy: u32,
) -> Result<Decision, String> {
    if now > expiry {
        return persist(root, done(caller, preview_id, content_id, "stale", policy_version));
    }
    if grant_caller.is_none() {
        return persist(root, done(caller, preview_id, content_id, "denied", policy_version));
    }
    if reserved {
        return persist(root, done(caller, preview_id, content_id, "needs_authority", policy_version));
    }
    if caller != intended || grant_caller == Some(caller) {
        return persist(root, done(caller, preview_id, content_id, "denied", policy_version));
    }
    if grant_caller != Some("owner") {
        return persist(root, done(caller, preview_id, content_id, "denied", policy_version));
    }
    if expected_content.is_some_and(|expected| expected != content_id) {
        return persist(root, done(caller, preview_id, content_id, "stale", policy_version));
    }
    if current_policy != policy_version {
        return persist(root, done(caller, preview_id, content_id, "stale", current_policy));
    }
    let _guard = APPLY.lock().unwrap();
    if let Some(existing) = load(root).get(&format!("dec-{preview_id}")).cloned() {
        if existing.caller == caller && existing.status == "uncertain" {
            return reconcile(root, existing);
        }
    }
    let dest = root.join("report.txt");
    if dest.exists() {
        return persist(root, done(caller, preview_id, content_id, "stale", policy_version));
    }
    fs::create_dir_all(root).map_err(|err| err.to_string())?;
    persist(root, done(caller, preview_id, content_id, "applying", policy_version))?;
    {
        use std::io::Write;
        match fs::OpenOptions::new().write(true).create_new(true).open(&dest) {
            Ok(mut file) => file
                .write_all(content_id.as_bytes())
                .map_err(|err| err.to_string())?,
            Err(_) => {
                return persist(root, done(caller, preview_id, content_id, "stale", policy_version));
            }
        }
    }
    if crash {
        return persist(root, done(caller, preview_id, content_id, "uncertain", policy_version));
    }
    persist(root, done(caller, preview_id, content_id, "applied", policy_version))
}

fn reconcile(root: &Path, mut decision: Decision) -> Result<Decision, String> {
    let dest = root.join("report.txt");
    if dest.exists() {
        let bytes = fs::read_to_string(&dest).unwrap_or_default();
        if bytes == decision.content_id {
            decision.status = "applied".into();
        } else {
            decision.status = "uncertain".into();
        }
    } else {
        fs::write(&dest, &decision.content_id).map_err(|err| err.to_string())?;
        decision.status = "applied".into();
    }
    persist(root, decision)
}

pub fn load_decision(root: &Path, caller: &str, decision_id: &str) -> Result<Decision, String> {
    let all = load(root);
    let decision = all
        .get(decision_id)
        .ok_or_else(|| "decision was not found".to_string())?;
    if decision.caller != caller {
        return Err("decision is not visible".into());
    }
    Ok(decision.clone())
}

fn persist(root: &Path, decision: Decision) -> Result<Decision, String> {
    save(root, &decision)?;
    Ok(decision)
}

fn done(caller: &str, preview_id: &str, content_id: &str, status: &str, policy_version: u32) -> Decision {
    Decision {
        decision_id: format!("dec-{preview_id}"),
        caller: caller.into(),
        preview_id: preview_id.into(),
        content_id: content_id.into(),
        status: status.into(),
        policy_version,
    }
}

fn load(root: &Path) -> BTreeMap<String, Decision> {
    fs::read_to_string(path(root))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save(root: &Path, decision: &Decision) -> Result<(), String> {
    fs::create_dir_all(root).map_err(|err| err.to_string())?;
    let mut all = load(root);
    all.insert(decision.decision_id.clone(), decision.clone());
    fs::write(path(root), serde_json::to_vec_pretty(&all).unwrap()).map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    fn root() -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "useless-f10-{}-{}",
            std::process::id(),
            hex::encode(rand::random::<[u8; 4]>())
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn f10_one_write_and_refusals() {
        let dir = root();
        let first = submit(&dir, "reporter", "p1", "bytes", Some("owner"), false, 1, 10).unwrap();
        assert_eq!(first.status, "applied");
        assert_eq!(
            load_decision(&dir, "reporter", &first.decision_id)
                .unwrap()
                .status,
            "applied"
        );
        let second = submit(&dir, "reporter", "p1", "bytes", Some("owner"), false, 1, 10).unwrap();
        assert_eq!(second.status, "stale");
        let wrong = submit_as(
            &dir,
            "other",
            "reporter",
            "p2",
            "bytes",
            Some("owner"),
            false,
            1,
            10,
            None,
            false,
            1,
            1,
        )
        .unwrap();
        assert_eq!(wrong.status, "denied");
        let altered = submit_as(
            &dir,
            "reporter",
            "reporter",
            "p2b",
            "changed",
            Some("owner"),
            false,
            1,
            10,
            Some("bytes"),
            false,
            1,
            1,
        )
        .unwrap();
        assert_eq!(altered.status, "stale");
        let self_approve = submit(&dir, "reporter", "p3", "bytes", Some("reporter"), false, 1, 10).unwrap();
        assert_eq!(self_approve.status, "denied");
        let expired = submit(&dir, "reporter", "p4", "bytes", Some("owner"), false, 20, 10).unwrap();
        assert_eq!(expired.status, "stale");
        let reserved = submit(&dir, "reporter", "p5", "bytes", Some("owner"), true, 1, 10).unwrap();
        assert_eq!(reserved.status, "needs_authority");
        let denied = submit(&dir, "reporter", "p6", "bytes", None, false, 1, 10).unwrap();
        assert_eq!(denied.status, "denied");
        let redirected = submit_to(
            &dir,
            "reporter",
            "p7",
            "bytes",
            "other.txt",
            Some("owner"),
            false,
            1,
            10,
        )
        .unwrap();
        assert_eq!(redirected.status, "stale");
        assert!(!dir.join("other.txt").exists());
        assert_eq!(fs::read_to_string(dir.join("report.txt")).unwrap(), "bytes");
        let crash_dir = root();
        let crashed = submit_as(
            &crash_dir,
            "reporter",
            "reporter",
            "pc",
            "bytes",
            Some("owner"),
            false,
            1,
            10,
            None,
            true,
            1,
            1,
        )
        .unwrap();
        assert_eq!(crashed.status, "uncertain");
        assert_eq!(fs::read_to_string(crash_dir.join("report.txt")).unwrap(), "bytes");
        let reconciled = submit_as(
            &crash_dir,
            "reporter",
            "reporter",
            "pc",
            "bytes",
            Some("owner"),
            false,
            1,
            10,
            None,
            false,
            1,
            1,
        )
        .unwrap();
        assert_eq!(reconciled.status, "applied");
        let policy_dir = root();
        let changed_policy = submit_as(
            &policy_dir,
            "reporter",
            "reporter",
            "pp",
            "bytes",
            Some("owner"),
            false,
            1,
            10,
            None,
            false,
            1,
            2,
        )
        .unwrap();
        assert_eq!(changed_policy.status, "stale");
        assert!(!policy_dir.join("report.txt").exists());
        let _ = fs::remove_dir_all(policy_dir);
        let dir2 = root();
        let a = dir2.clone();
        let b = dir2.clone();
        let t1 = thread::spawn(move || submit(&a, "reporter", "px", "one", Some("owner"), false, 1, 10).unwrap());
        let t2 = thread::spawn(move || submit(&b, "reporter", "px", "one", Some("owner"), false, 1, 10).unwrap());
        let r1 = t1.join().unwrap();
        let r2 = t2.join().unwrap();
        let applied = [r1.status, r2.status].iter().filter(|item| *item == "applied").count();
        assert_eq!(applied, 1);
        let _ = fs::remove_dir_all(dir);
        let _ = fs::remove_dir_all(dir2);
        let _ = fs::remove_dir_all(crash_dir);
    }
}
