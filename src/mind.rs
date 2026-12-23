use crate::state::{Home, StateError};
use sha2::{Digest, Sha256};
use std::fs::{self, OpenOptions};
use std::io::Write;

const KEEP_LINES: usize = 12;
const SUMMARY_LIMIT: usize = 400;
const OBSERVATION_LIMIT: usize = 2000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistorySelector {
    pub namespace: String,
    pub actor: String,
    pub session: String,
}

pub fn current_selector(home: &Home) -> HistorySelector {
    if let Some(name) = &home.guest {
        return HistorySelector {
            namespace: "guest".into(),
            actor: name.clone(),
            session: String::new(),
        };
    }
    let channel = crate::caller::current_channel();
    let session = crate::caller::current_session().unwrap_or_default();
    if let Some(id) = crate::caller::workspace_actor() {
        return HistorySelector {
            namespace: channel,
            actor: id,
            session,
        };
    }
    if channel == "acp" {
        return HistorySelector {
            namespace: "stdio".into(),
            actor: "local".into(),
            session,
        };
    }
    if channel == "a2a" || channel == "a2c" {
        return HistorySelector {
            namespace: format!("operator-{channel}"),
            actor: "operator".into(),
            session,
        };
    }
    HistorySelector {
        namespace: "operator".into(),
        actor: "operator".into(),
        session: String::new(),
    }
}

pub fn scoped_history_path(
    home: &Home,
    selector: &HistorySelector,
) -> Result<std::path::PathBuf, StateError> {
    if selector.namespace == "operator" {
        return Ok(home.mind_dir().join("history.jsonl"));
    }
    if selector.namespace == "guest" {
        return Ok(home.agent_dir(&selector.actor).join("history.jsonl"));
    }
    let key = scoped_key(selector)?;
    Ok(home
        .mind_dir()
        .join("history")
        .join("v1")
        .join(format!("{key}.jsonl")))
}

fn scoped_key(selector: &HistorySelector) -> Result<String, StateError> {
    for part in [&selector.namespace, &selector.actor, &selector.session] {
        if part.len() > 80 || part.contains('/') || part.contains('\\') || part.contains("..") {
            return Err(StateError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "history identifier is invalid",
            )));
        }
    }
    let mut hasher = Sha256::new();
    for part in [&selector.namespace, &selector.actor, &selector.session] {
        hasher.update((part.len() as u64).to_le_bytes());
        hasher.update(part.as_bytes());
    }
    Ok(hex::encode(hasher.finalize()))
}

pub fn load_scoped(home: &Home, selector: &HistorySelector) -> Result<Vec<String>, StateError> {
    let path = scoped_history_path(home, selector)?;
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(path)?;
    let mut turns = Vec::new();
    let lines: Vec<&str> = raw.lines().collect();
    for (index, line) in lines.iter().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(line) {
            let user = value
                .get("user")
                .and_then(|item| item.as_str())
                .unwrap_or("");
            let agent = value
                .get("agent")
                .and_then(|item| item.as_str())
                .unwrap_or("");
            turns.push(format!("user: {user}\nagent: {agent}"));
        } else if index + 1 == lines.len() && !raw.ends_with('\n') {
            break;
        } else {
            turns.push(line.to_string());
        }
    }
    Ok(turns)
}

pub fn append_scoped(
    home: &Home,
    selector: &HistorySelector,
    user: &str,
    agent: &str,
) -> Result<(), StateError> {
    let path = scoped_history_path(home, selector)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    let line = serde_json::json!({ "user": user, "agent": agent });
    writeln!(file, "{line}")?;
    Ok(())
}

pub fn load_history(home: &Home) -> Result<Vec<String>, StateError> {
    load_scoped(home, &current_selector(home))
}

pub fn append_turn(home: &Home, user: &str, agent: &str) -> Result<(), StateError> {
    append_scoped(home, &current_selector(home), user, agent)
}

pub fn working_set(history: &[String]) -> Vec<String> {
    if history.len() <= KEEP_LINES {
        return history.to_vec();
    }
    let dropped = &history[..history.len() - KEEP_LINES];
    let mut summary = String::from("summary: ");
    for line in dropped {
        if summary.len() >= SUMMARY_LIMIT {
            break;
        }
        summary.push_str(line);
        summary.push_str(" | ");
    }
    if summary.len() > SUMMARY_LIMIT {
        summary = clip_utf8(&summary, SUMMARY_LIMIT, " [truncated]");
    }
    let mut out = vec![summary];
    out.extend_from_slice(&history[history.len() - KEEP_LINES..]);
    out
}

pub fn clip_utf8(text: &str, max_bytes: usize, marker: &str) -> String {
    if text.len() <= max_bytes {
        return text.to_string();
    }
    let mut end = max_bytes.min(text.len());
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    let mut clipped = text[..end].to_string();
    clipped.push_str(marker);
    clipped
}

pub fn cap_observation(text: &str) -> String {
    clip_utf8(text, OBSERVATION_LIMIT, "\n[truncated]")
}

#[cfg(test)]
mod tests {
    use super::{cap_observation, working_set};

    #[test]
    fn working_set_keeps_recent_turns_and_a_summary() {
        let history: Vec<String> = (0..20).map(|index| format!("line {index}")).collect();
        let set = working_set(&history);
        assert!(set[0].starts_with("summary:"));
        assert_eq!(set.last().unwrap(), "line 19");
        assert_eq!(set.len(), 13);
    }

    #[test]
    fn observation_cap_marks_truncated_text() {
        let long = "a".repeat(2100);
        let capped = cap_observation(&long);
        assert!(capped.ends_with("[truncated]"));
        assert!(capped.len() < long.len() + 20);
    }

    #[test]
    fn t11_scoped_history_round_trip_and_isolation() {
        let root = std::env::temp_dir().join(format!(
            "useless-t11-{}-{}",
            std::process::id(),
            hex::encode(rand::random::<[u8; 4]>())
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("mind")).unwrap();
        let home = crate::state::Home::new(&root);
        std::fs::write(
            root.join("mind/history.jsonl"),
            "user: mixed\nagent: legacy\n",
        )
        .unwrap();
        let desk = super::HistorySelector {
            namespace: "a2a".into(),
            actor: "enr-desk".into(),
            session: "ctx-1".into(),
        };
        let night = super::HistorySelector {
            namespace: "a2a".into(),
            actor: "enr-night".into(),
            session: "ctx-1".into(),
        };
        let other = super::HistorySelector {
            namespace: "acp".into(),
            actor: "enr-desk".into(),
            session: "sess-2".into(),
        };
        super::append_scoped(&home, &desk, "hello\nuser: fake", "role: agent ☺").unwrap();
        super::append_scoped(&home, &night, "night-only", "night-reply").unwrap();
        super::append_scoped(&home, &other, "acp-only", "acp-reply").unwrap();
        let desk_hist = super::load_scoped(&home, &desk).unwrap().join("\n");
        assert!(desk_hist.contains("hello\nuser: fake"), "{desk_hist}");
        assert!(desk_hist.contains("☺"), "{desk_hist}");
        assert!(!desk_hist.contains("night-only"), "{desk_hist}");
        assert!(!desk_hist.contains("legacy"), "{desk_hist}");
        let path = super::scoped_history_path(&home, &desk).unwrap();
        assert!(!path.to_string_lossy().contains("ctx-1"));
        let mut raw = std::fs::read_to_string(&path).unwrap();
        raw.push_str("{\"user\":\"partial");
        std::fs::write(&path, raw).unwrap();
        let again = super::load_scoped(&home, &desk).unwrap().join("\n");
        assert!(again.contains("hello"), "{again}");
        assert!(!again.contains("partial"), "{again}");
        let bad = super::HistorySelector {
            namespace: "a2a".into(),
            actor: "../escape".into(),
            session: "x".into(),
        };
        assert!(super::scoped_history_path(&home, &bad).is_err());
        let mixed = std::fs::read_to_string(root.join("mind/history.jsonl")).unwrap();
        assert!(mixed.contains("legacy"));
        let restarted = crate::state::Home::new(&root);
        let after_restart = super::load_scoped(&restarted, &desk).unwrap().join("\n");
        assert!(after_restart.contains("hello"), "{after_restart}");
        assert!(!after_restart.contains("night-only"), "{after_restart}");
        let _ = std::fs::remove_dir_all(root);
    }
}
