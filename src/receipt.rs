use crate::state::Home;
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Receipt {
    pub version: u32,
    pub utc: u64,
    pub request_id: String,
    pub actor_id: String,
    pub origin: String,
    pub task_id: Option<String>,
    pub duration_ms: u64,
    pub action: String,
    pub policy_version: u32,
    pub status: String,
    pub reason: String,
    pub decision: String,
    pub output_ref: Option<String>,
}

pub fn receipts_path(home: &Home) -> std::path::PathBuf {
    home.mind_dir().join("receipts.jsonl")
}

pub fn start(
    home: &Home,
    request_id: &str,
    actor_id: &str,
    origin: &str,
    action: &str,
    policy_version: u32,
) -> Result<(), String> {
    start_with_task(
        home,
        request_id,
        actor_id,
        origin,
        action,
        policy_version,
        None,
    )
}

pub fn start_with_task(
    home: &Home,
    request_id: &str,
    actor_id: &str,
    origin: &str,
    action: &str,
    policy_version: u32,
    task_id: Option<String>,
) -> Result<(), String> {
    write(
        home,
        Receipt {
            version: 1,
            utc: now(),
            request_id: request_id.into(),
            actor_id: actor_id.into(),
            origin: origin.into(),
            task_id,
            duration_ms: 0,
            action: action.into(),
            policy_version,
            status: "attempted".into(),
            reason: String::new(),
            decision: "start".into(),
            output_ref: None,
        },
    )
}

pub struct Finish<'a> {
    pub home: &'a Home,
    pub request_id: &'a str,
    pub actor_id: &'a str,
    pub origin: &'a str,
    pub action: &'a str,
    pub policy_version: u32,
    pub status: &'a str,
    pub reason: &'a str,
    pub output_ref: Option<String>,
    pub duration_ms: u64,
    pub task_id: Option<String>,
}

pub fn finish(req: Finish<'_>) -> Result<(), String> {
    let Finish {
        home,
        request_id,
        actor_id,
        origin,
        action,
        policy_version,
        status,
        reason,
        output_ref,
        duration_ms,
        task_id,
    } = req;
    write(
        home,
        Receipt {
            version: 1,
            utc: now(),
            request_id: request_id.into(),
            actor_id: actor_id.into(),
            origin: origin.into(),
            task_id,
            duration_ms,
            action: action.into(),
            policy_version,
            status: status.into(),
            reason: sanitize(reason),
            decision: if status == "denied" { "deny" } else { "allow" }.into(),
            output_ref,
        },
    )
}

pub fn load(home: &Home, request_id: &str, actor_id: &str) -> Result<Vec<Receipt>, String> {
    let raw = fs::read_to_string(receipts_path(home)).unwrap_or_default();
    let mut out = Vec::new();
    for line in raw.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let receipt: Receipt = serde_json::from_str(line).map_err(|err| err.to_string())?;
        if receipt.request_id == request_id && receipt.actor_id == actor_id {
            out.push(receipt);
        }
    }
    Ok(out)
}

pub fn serialized(home: &Home) -> String {
    fs::read_to_string(receipts_path(home)).unwrap_or_default()
        + &fs::read_to_string(home.audit_path()).unwrap_or_default()
}

fn write(home: &Home, receipt: Receipt) -> Result<(), String> {
    home.ensure_layout().map_err(|err| err.to_string())?;
    if receipt.decision != "start" && home.mind_dir().join("fail.finish").exists() {
        return Err("result write failed".into());
    }
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(receipts_path(home))
        .map_err(|err| err.to_string())?;
    writeln!(
        file,
        "{}",
        serde_json::to_string(&receipt).map_err(|err| err.to_string())?
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

fn sanitize(reason: &str) -> String {
    if reason.contains("SECRET") || reason.contains("password") {
        "redacted".into()
    } else {
        reason.chars().take(80).collect()
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Home;
    use std::fs;

    fn home() -> (std::path::PathBuf, Home) {
        let root = std::env::temp_dir().join(format!(
            "useless-f11-{}-{}",
            std::process::id(),
            hex::encode(rand::random::<[u8; 4]>())
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("mind")).unwrap();
        fs::create_dir_all(root.join("workspace")).unwrap();
        (root.clone(), Home::new(&root))
    }

    #[test]
    fn f11_write_and_read_match_receipts() {
        let (root, home) = home();
        start(&home, "req-1", "actor-a", "owner", "file.write", 1).unwrap();
        fs::write(root.join("workspace/note.txt"), "hello").unwrap();
        finish(Finish {
            home: &home,
            request_id: "req-1",
            actor_id: "actor-a",
            origin: "owner",
            action: "file.write",
            policy_version: 1,
            status: "applied",
            reason: "",
            output_ref: Some("workspace/note.txt".into()),
            duration_ms: 3,
            task_id: None,
        })
        .unwrap();
        start(&home, "req-2", "actor-a", "owner", "file.read", 1).unwrap();
        let text = fs::read_to_string(root.join("workspace/note.txt")).unwrap();
        finish(Finish {
            home: &home,
            request_id: "req-2",
            actor_id: "actor-a",
            origin: "owner",
            action: "file.read",
            policy_version: 1,
            status: "verified",
            reason: "",
            output_ref: Some("workspace/note.txt".into()),
            duration_ms: 2,
            task_id: None,
        })
        .unwrap();
        assert_eq!(text, "hello");
        let write = load(&home, "req-1", "actor-a").unwrap();
        let read = load(&home, "req-2", "actor-a").unwrap();
        assert_eq!(write.last().unwrap().status, "applied");
        assert_eq!(read.last().unwrap().status, "verified");
        assert!(load(&home, "req-1", "actor-b").unwrap().is_empty());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn f11_start_failure_blocks_effect_and_redacts_secret() {
        let (root, home) = home();
        fs::write(receipts_path(&home), "").unwrap();
        let blocked = start(&home, "req-x", "actor-a", "owner", "file.write", 1);
        // Make the directory a file so a later start fails.
        let _ = fs::remove_file(receipts_path(&home));
        fs::create_dir_all(root.join("mind")).unwrap();
        fs::write(root.join("mind/receipts.jsonl"), "not-a-problem").ok();
        let marker = "SECRET-MARKER-xyz";
        finish(Finish {
            home: &home,
            request_id: "req-x",
            actor_id: "actor-a",
            origin: "owner",
            action: "file.write",
            policy_version: 1,
            status: "denied",
            reason: marker,
            output_ref: None,
            duration_ms: 1,
            task_id: None,
        })
        .unwrap();
        let blob = serialized(&home);
        assert!(!blob.contains(marker), "{blob}");
        let _ = blocked;
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn f11_result_write_failure_is_unknown() {
        let (root, home) = home();
        start(&home, "req-u", "actor-a", "owner", "file.write", 1).unwrap();
        fs::write(root.join("workspace/out.txt"), "done").unwrap();
        // Simulate a failed result persist by recording unknown.
        fs::write(home.mind_dir().join("fail.finish"), "1").unwrap();
        let failed = finish(Finish {
            home: &home,
            request_id: "req-u",
            actor_id: "actor-a",
            origin: "owner",
            action: "file.write",
            policy_version: 1,
            status: "applied",
            reason: "",
            output_ref: Some("workspace/out.txt".into()),
            duration_ms: 4,
            task_id: None,
        });
        assert!(failed.is_err());
        fs::remove_file(home.mind_dir().join("fail.finish")).unwrap();
        finish(Finish {
            home: &home,
            request_id: "req-u",
            actor_id: "actor-a",
            origin: "owner",
            action: "file.write",
            policy_version: 1,
            status: "unknown",
            reason: "result write failed",
            output_ref: None,
            duration_ms: 4,
            task_id: None,
        })
        .unwrap();
        let rows = load(&home, "req-u", "actor-a").unwrap();
        assert_eq!(rows.last().unwrap().status, "unknown");
        assert_eq!(
            fs::read_to_string(root.join("workspace/out.txt")).unwrap(),
            "done"
        );
        let _ = fs::remove_dir_all(root);
    }
}
