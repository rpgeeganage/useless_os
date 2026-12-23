use crate::state::{Home, StateError};
use std::fs::{self, OpenOptions};
use std::io::Write;

const KEEP_LINES: usize = 12;
const SUMMARY_LIMIT: usize = 400;
const OBSERVATION_LIMIT: usize = 2000;

pub fn load_history(home: &Home) -> Result<Vec<String>, StateError> {
    let path = home.history_path();
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(path)?;
    Ok(raw
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(line) {
                let user = value.get("user").and_then(|item| item.as_str()).unwrap_or("");
                let agent = value.get("agent").and_then(|item| item.as_str()).unwrap_or("");
                format!("user: {user}\nagent: {agent}")
            } else {
                line.to_string()
            }
        })
        .collect())
}

pub fn append_turn(home: &Home, user: &str, agent: &str) -> Result<(), StateError> {
    if let Some(parent) = home.history_path().parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(home.history_path())?;
    if crate::caller::current_caller().is_some() {
        let line = serde_json::json!({ "user": user, "agent": agent });
        writeln!(file, "{line}")?;
    } else {
        writeln!(file, "user: {user}")?;
        writeln!(file, "agent: {agent}")?;
    }
    Ok(())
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
        summary.truncate(SUMMARY_LIMIT);
    }
    let mut out = vec![summary];
    out.extend_from_slice(&history[history.len() - KEEP_LINES..]);
    out
}

pub fn cap_observation(text: &str) -> String {
    if text.len() <= OBSERVATION_LIMIT {
        return text.to_string();
    }
    let mut clipped = text[..OBSERVATION_LIMIT].to_string();
    clipped.push_str("\n[truncated]");
    clipped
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
}
