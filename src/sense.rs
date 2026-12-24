use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const ALLOWED: &[&str] = &[
    "camera.detach",
    "disk.full",
    "Attached",
    "Detached",
    "Gap",
    "CopyVerified",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Question {
    pub caller: String,
    pub question_id: String,
    pub event_a: String,
    pub event_b: String,
    pub expires_at: u64,
    pub comparison: String,
    pub state: String,
    pub answer: Option<bool>,
    pub refs: Vec<String>,
    pub first_a: Option<u64>,
    pub first_b: Option<u64>,
}

pub fn store_path(root: &Path) -> PathBuf {
    root.join("questions.json")
}

pub struct Ask<'a> {
    pub root: &'a Path,
    pub caller: &'a str,
    pub question_id: &'a str,
    pub event_a: &'a str,
    pub event_b: &'a str,
    pub expires_at: u64,
    pub grants: &'a [&'a str],
    pub now: u64,
}

pub fn ask(req: Ask<'_>) -> Result<Question, String> {
    let Ask {
        root,
        caller,
        question_id,
        event_a,
        event_b,
        expires_at,
        grants,
        now,
    } = req;
    if event_a.contains(' ') || event_b.contains("select") || event_a.contains(";") {
        return Err("arbitrary query rejected".into());
    }
    if !ALLOWED.contains(&event_a) || !ALLOWED.contains(&event_b) {
        return Err("event kind is not allowlisted".into());
    }
    if !grants.contains(&event_a) || !grants.contains(&event_b) || !grants.contains(&"watch") {
        return Ok(denied(caller, question_id, event_a, event_b, expires_at));
    }
    let mut all = load(root);
    if let Some(existing) = all.get(question_id) {
        if existing.caller != caller {
            return Err("question is not visible".into());
        }
        return Ok(existing.clone());
    }
    let question = Question {
        caller: caller.into(),
        question_id: question_id.into(),
        event_a: event_a.into(),
        event_b: event_b.into(),
        expires_at,
        comparison: "before".into(),
        state: if now >= expires_at {
            "unknown".into()
        } else {
            "watching".into()
        },
        answer: None,
        refs: Vec::new(),
        first_a: None,
        first_b: None,
    };
    all.insert(question_id.into(), question.clone());
    save(root, &all)?;
    Ok(question)
}

pub fn observe(
    root: &Path,
    question_id: &str,
    kind: &str,
    seq: u64,
    coverage: &str,
    now: u64,
) -> Result<Question, String> {
    let mut all = load(root);
    let question = all
        .get_mut(question_id)
        .ok_or_else(|| "question was not found".to_string())?;
    if question.state != "watching" {
        return Ok(question.clone());
    }
    if now >= question.expires_at {
        question.state = "unknown".into();
        save(root, &all)?;
        return Ok(all.get(question_id).unwrap().clone());
    }
    if coverage == "gap" || kind == "Gap" {
        question.state = "unknown".into();
        save(root, &all)?;
        return Ok(all.get(question_id).unwrap().clone());
    }
    if kind == question.event_a && question.first_a.is_none() {
        question.first_a = Some(seq);
        question.refs.push(format!("seq:{seq}"));
    }
    if kind == question.event_b && question.first_b.is_none() {
        question.first_b = Some(seq);
        question.refs.push(format!("seq:{seq}"));
    }
    if let (Some(a), Some(b)) = (question.first_a, question.first_b) {
        question.answer = Some(a < b);
        question.state = "answered".into();
    }
    let out = question.clone();
    save(root, &all)?;
    Ok(out)
}

pub fn cancel(root: &Path, caller: &str, question_id: &str) -> Result<Question, String> {
    let mut all = load(root);
    let question = all
        .get_mut(question_id)
        .ok_or_else(|| "question was not found".to_string())?;
    if question.caller != caller {
        return Err("question is not visible".into());
    }
    question.state = "cancelled".into();
    let out = question.clone();
    save(root, &all)?;
    Ok(out)
}

pub fn read(root: &Path, caller: &str, question_id: &str) -> Result<Question, String> {
    let all = load(root);
    let question = all
        .get(question_id)
        .ok_or_else(|| "question was not found".to_string())?;
    if question.caller != caller {
        return Err("question is not visible".into());
    }
    Ok(question.clone())
}

fn denied(
    caller: &str,
    question_id: &str,
    event_a: &str,
    event_b: &str,
    expires_at: u64,
) -> Question {
    Question {
        caller: caller.into(),
        question_id: question_id.into(),
        event_a: event_a.into(),
        event_b: event_b.into(),
        expires_at,
        comparison: "before".into(),
        state: "denied".into(),
        answer: None,
        refs: Vec::new(),
        first_a: None,
        first_b: None,
    }
}

fn load(root: &Path) -> BTreeMap<String, Question> {
    fs::read_to_string(store_path(root))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save(root: &Path, all: &BTreeMap<String, Question>) -> Result<(), String> {
    fs::create_dir_all(root).map_err(|err| err.to_string())?;
    fs::write(store_path(root), serde_json::to_vec_pretty(all).unwrap())
        .map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "useless-f02-{}-{}",
            std::process::id(),
            hex::encode(rand::random::<[u8; 4]>())
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn f02_order_gap_expiry_cancel_and_restart() {
        let dir = root();
        let grants = ["camera.detach", "disk.full", "watch"];
        ask(Ask {
            root: &dir,
            caller: "owner",
            question_id: "q1",
            event_a: "camera.detach",
            event_b: "disk.full",
            expires_at: 50,
            grants: &grants,
            now: 1,
        })
        .unwrap();
        observe(&dir, "q1", "camera.detach", 1, "complete", 2).unwrap();
        let answered = observe(&dir, "q1", "disk.full", 2, "complete", 3).unwrap();
        assert_eq!(answered.state, "answered");
        assert_eq!(answered.answer, Some(true));
        let again = read(&dir, "owner", "q1").unwrap();
        assert_eq!(again.refs.len(), 2);

        ask(Ask {
            root: &dir,
            caller: "owner",
            question_id: "q2",
            event_a: "camera.detach",
            event_b: "disk.full",
            expires_at: 50,
            grants: &grants,
            now: 1,
        })
        .unwrap();
        observe(&dir, "q2", "disk.full", 1, "complete", 2).unwrap();
        let reverse = observe(&dir, "q2", "camera.detach", 2, "complete", 3).unwrap();
        assert_eq!(reverse.answer, Some(false));

        ask(Ask {
            root: &dir,
            caller: "owner",
            question_id: "q3",
            event_a: "camera.detach",
            event_b: "disk.full",
            expires_at: 50,
            grants: &grants,
            now: 1,
        })
        .unwrap();
        observe(&dir, "q3", "camera.detach", 1, "complete", 2).unwrap();
        assert_eq!(read(&dir, "owner", "q3").unwrap().state, "watching");

        ask(Ask {
            root: &dir,
            caller: "owner",
            question_id: "q4",
            event_a: "camera.detach",
            event_b: "disk.full",
            expires_at: 50,
            grants: &grants,
            now: 1,
        })
        .unwrap();
        let gap = observe(&dir, "q4", "Gap", 1, "gap", 2).unwrap();
        assert_eq!(gap.state, "unknown");

        ask(Ask {
            root: &dir,
            caller: "owner",
            question_id: "q5",
            event_a: "camera.detach",
            event_b: "disk.full",
            expires_at: 5,
            grants: &grants,
            now: 1,
        })
        .unwrap();
        let expired = observe(&dir, "q5", "camera.detach", 1, "complete", 9).unwrap();
        assert_eq!(expired.state, "unknown");

        let declined = ask(Ask {
            root: &dir,
            caller: "owner",
            question_id: "q6",
            event_a: "camera.detach",
            event_b: "disk.full",
            expires_at: 50,
            grants: &[],
            now: 1,
        })
        .unwrap();
        assert_eq!(declined.state, "denied");

        ask(Ask {
            root: &dir,
            caller: "owner",
            question_id: "q7",
            event_a: "camera.detach",
            event_b: "disk.full",
            expires_at: 50,
            grants: &grants,
            now: 1,
        })
        .unwrap();
        cancel(&dir, "owner", "q7").unwrap();
        assert_eq!(read(&dir, "owner", "q7").unwrap().state, "cancelled");
        assert!(read(&dir, "other", "q1").is_err());
        let restarted = read(&dir, "owner", "q1").unwrap();
        assert_eq!(restarted.state, "answered");
        assert_eq!(restarted.answer, Some(true));
        assert_eq!(restarted.refs.len(), 2);
        assert!(cancel(&dir, "other", "q1").is_err());
        let stored = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|item| item.file_name())
            .collect::<Vec<_>>();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0], "questions.json");
        let blob = fs::read_to_string(dir.join("questions.json")).unwrap();
        assert!(!blob.contains(".jpg") && !blob.contains("transcript") && !blob.contains("frame"));
        let _ = fs::remove_dir_all(dir);
    }
}
