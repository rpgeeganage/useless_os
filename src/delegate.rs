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

pub struct Submit<'a> {
    pub root: &'a Path,
    pub caller: &'a str,
    pub preview_id: &'a str,
    pub content_id: &'a str,
    pub grant_caller: Option<&'a str>,
    pub reserved: bool,
    pub now: u64,
    pub expiry: u64,
}

pub struct SubmitAs<'a> {
    pub root: &'a Path,
    pub caller: &'a str,
    pub intended: &'a str,
    pub preview_id: &'a str,
    pub content_id: &'a str,
    pub grant_caller: Option<&'a str>,
    pub reserved: bool,
    pub now: u64,
    pub expiry: u64,
    pub expected_content: Option<&'a str>,
    pub crash: bool,
    pub policy_version: u32,
    pub current_policy: u32,
}

pub fn submit(req: Submit<'_>) -> Result<Decision, String> {
    submit_to(req, "report.txt")
}

pub fn submit_to(req: Submit<'_>, target: &str) -> Result<Decision, String> {
    if target != "report.txt" {
        return persist(
            req.root,
            done(req.caller, req.preview_id, req.content_id, "stale", 1),
        );
    }
    submit_as(SubmitAs {
        root: req.root,
        caller: req.caller,
        intended: req.caller,
        preview_id: req.preview_id,
        content_id: req.content_id,
        grant_caller: req.grant_caller,
        reserved: req.reserved,
        now: req.now,
        expiry: req.expiry,
        expected_content: None,
        crash: false,
        policy_version: 1,
        current_policy: 1,
    })
}

pub fn submit_as(req: SubmitAs<'_>) -> Result<Decision, String> {
    let SubmitAs {
        root,
        caller,
        intended,
        preview_id,
        content_id,
        grant_caller,
        reserved,
        now,
        expiry,
        expected_content,
        crash,
        policy_version,
        current_policy,
    } = req;
    if now > expiry {
        return persist(
            root,
            done(caller, preview_id, content_id, "stale", policy_version),
        );
    }
    if grant_caller.is_none() {
        return persist(
            root,
            done(caller, preview_id, content_id, "denied", policy_version),
        );
    }
    if reserved {
        return persist(
            root,
            done(
                caller,
                preview_id,
                content_id,
                "needs_authority",
                policy_version,
            ),
        );
    }
    if caller != intended || grant_caller == Some(caller) {
        return persist(
            root,
            done(caller, preview_id, content_id, "denied", policy_version),
        );
    }
    if grant_caller != Some("owner") {
        return persist(
            root,
            done(caller, preview_id, content_id, "denied", policy_version),
        );
    }
    if expected_content.is_some_and(|expected| expected != content_id) {
        return persist(
            root,
            done(caller, preview_id, content_id, "stale", policy_version),
        );
    }
    if current_policy != policy_version {
        return persist(
            root,
            done(caller, preview_id, content_id, "stale", current_policy),
        );
    }
    let _guard = APPLY.lock().unwrap();
    if let Some(existing) = load(root).get(&format!("dec-{preview_id}")).cloned() {
        if existing.caller == caller && existing.status == "uncertain" {
            return reconcile(root, existing);
        }
    }
    let dest = root.join("report.txt");
    if dest.exists() {
        return persist(
            root,
            done(caller, preview_id, content_id, "stale", policy_version),
        );
    }
    fs::create_dir_all(root).map_err(|err| err.to_string())?;
    persist(
        root,
        done(caller, preview_id, content_id, "applying", policy_version),
    )?;
    {
        use std::io::Write;
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&dest)
        {
            Ok(mut file) => file
                .write_all(content_id.as_bytes())
                .map_err(|err| err.to_string())?,
            Err(_) => {
                return persist(
                    root,
                    done(caller, preview_id, content_id, "stale", policy_version),
                );
            }
        }
    }
    if crash {
        return persist(
            root,
            done(caller, preview_id, content_id, "uncertain", policy_version),
        );
    }
    persist(
        root,
        done(caller, preview_id, content_id, "applied", policy_version),
    )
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

fn done(
    caller: &str,
    preview_id: &str,
    content_id: &str,
    status: &str,
    policy_version: u32,
) -> Decision {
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

    fn base<'a>(root: &'a Path, preview_id: &'a str) -> Submit<'a> {
        Submit {
            root,
            caller: "reporter",
            preview_id,
            content_id: "bytes",
            grant_caller: Some("owner"),
            reserved: false,
            now: 1,
            expiry: 10,
        }
    }

    #[test]
    fn f10_one_write_and_refusals() {
        let dir = root();
        let first = submit(base(&dir, "p1")).unwrap();
        assert_eq!(first.status, "applied");
        assert_eq!(
            load_decision(&dir, "reporter", &first.decision_id)
                .unwrap()
                .status,
            "applied"
        );
        let second = submit(base(&dir, "p1")).unwrap();
        assert_eq!(second.status, "stale");
        let wrong = submit_as(SubmitAs {
            root: &dir,
            caller: "other",
            intended: "reporter",
            preview_id: "p2",
            content_id: "bytes",
            grant_caller: Some("owner"),
            reserved: false,
            now: 1,
            expiry: 10,
            expected_content: None,
            crash: false,
            policy_version: 1,
            current_policy: 1,
        })
        .unwrap();
        assert_eq!(wrong.status, "denied");
        let altered = submit_as(SubmitAs {
            root: &dir,
            caller: "reporter",
            intended: "reporter",
            preview_id: "p2b",
            content_id: "changed",
            grant_caller: Some("owner"),
            reserved: false,
            now: 1,
            expiry: 10,
            expected_content: Some("bytes"),
            crash: false,
            policy_version: 1,
            current_policy: 1,
        })
        .unwrap();
        assert_eq!(altered.status, "stale");
        let mut self_req = base(&dir, "p3");
        self_req.grant_caller = Some("reporter");
        let self_approve = submit(self_req).unwrap();
        assert_eq!(self_approve.status, "denied");
        let mut expired_req = base(&dir, "p4");
        expired_req.now = 20;
        let expired = submit(expired_req).unwrap();
        assert_eq!(expired.status, "stale");
        let mut reserved_req = base(&dir, "p5");
        reserved_req.reserved = true;
        let reserved = submit(reserved_req).unwrap();
        assert_eq!(reserved.status, "needs_authority");
        let mut denied_req = base(&dir, "p6");
        denied_req.grant_caller = None;
        let denied = submit(denied_req).unwrap();
        assert_eq!(denied.status, "denied");
        let redirected = submit_to(base(&dir, "p7"), "other.txt").unwrap();
        assert_eq!(redirected.status, "stale");
        assert!(!dir.join("other.txt").exists());
        assert_eq!(fs::read_to_string(dir.join("report.txt")).unwrap(), "bytes");
        let crash_dir = root();
        let crashed = submit_as(SubmitAs {
            root: &crash_dir,
            caller: "reporter",
            intended: "reporter",
            preview_id: "pc",
            content_id: "bytes",
            grant_caller: Some("owner"),
            reserved: false,
            now: 1,
            expiry: 10,
            expected_content: None,
            crash: true,
            policy_version: 1,
            current_policy: 1,
        })
        .unwrap();
        assert_eq!(crashed.status, "uncertain");
        assert_eq!(
            fs::read_to_string(crash_dir.join("report.txt")).unwrap(),
            "bytes"
        );
        let reconciled = submit_as(SubmitAs {
            root: &crash_dir,
            caller: "reporter",
            intended: "reporter",
            preview_id: "pc",
            content_id: "bytes",
            grant_caller: Some("owner"),
            reserved: false,
            now: 1,
            expiry: 10,
            expected_content: None,
            crash: false,
            policy_version: 1,
            current_policy: 1,
        })
        .unwrap();
        assert_eq!(reconciled.status, "applied");
        let policy_dir = root();
        let changed_policy = submit_as(SubmitAs {
            root: &policy_dir,
            caller: "reporter",
            intended: "reporter",
            preview_id: "pp",
            content_id: "bytes",
            grant_caller: Some("owner"),
            reserved: false,
            now: 1,
            expiry: 10,
            expected_content: None,
            crash: false,
            policy_version: 1,
            current_policy: 2,
        })
        .unwrap();
        assert_eq!(changed_policy.status, "stale");
        assert!(!policy_dir.join("report.txt").exists());
        let _ = fs::remove_dir_all(policy_dir);
        let dir2 = root();
        let a = dir2.clone();
        let b = dir2.clone();
        let t1 = thread::spawn(move || {
            let mut item = base(&a, "px");
            item.content_id = "one";
            submit(item).unwrap()
        });
        let t2 = thread::spawn(move || {
            let mut item = base(&b, "px");
            item.content_id = "one";
            submit(item).unwrap()
        });
        let r1 = t1.join().unwrap();
        let r2 = t2.join().unwrap();
        let applied = [r1.status, r2.status]
            .iter()
            .filter(|item| *item == "applied")
            .count();
        assert_eq!(applied, 1);
        let _ = fs::remove_dir_all(dir);
        let _ = fs::remove_dir_all(dir2);
        let _ = fs::remove_dir_all(crash_dir);
    }
}
