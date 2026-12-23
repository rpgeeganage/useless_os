use crate::state::{Home, StateError};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_REMINDERS: usize = 50;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Reminder {
    pub id: String,
    pub due_unix: u64,
    pub text: String,
    #[serde(default)]
    pub fired: bool,
}

pub fn reminders_path(home: &Home) -> PathBuf {
    match &home.guest {
        Some(name) => home.agent_dir(name).join("reminders.json"),
        None => home.mind_dir().join("reminders.json"),
    }
}

pub fn load(home: &Home) -> Result<Vec<Reminder>, StateError> {
    let path = reminders_path(home);
    if !path.exists() {
        return Ok(Vec::new());
    }
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

pub fn save(home: &Home, reminders: &[Reminder]) -> Result<(), StateError> {
    let path = reminders_path(home);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, serde_json::to_vec_pretty(reminders)?)?;
    Ok(())
}

pub fn set(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    let id = clean_id(target)?;
    let raw = text.unwrap_or("").trim();
    if raw.is_empty() {
        return Err("reminder text is required".into());
    }
    let (due_unix, message) = parse_when(raw)?;
    let mut reminders = load(home).map_err(|err| err.to_string())?;
    if let Some(existing) = reminders.iter_mut().find(|item| item.id == id) {
        existing.due_unix = due_unix;
        existing.text = message;
        existing.fired = false;
    } else {
        if reminders.len() >= MAX_REMINDERS {
            return Err("this mind already holds 50 reminders".into());
        }
        reminders.push(Reminder {
            id: id.clone(),
            due_unix,
            text: message,
            fired: false,
        });
    }
    reminders.sort_by_key(|item| item.due_unix);
    save(home, &reminders).map_err(|err| err.to_string())?;
    Ok(format!("reminder {id} due at {due_unix}"))
}

pub fn list(home: &Home) -> Result<String, String> {
    let reminders = load(home).map_err(|err| err.to_string())?;
    serde_json::to_string_pretty(&reminders).map_err(|err| err.to_string())
}

pub fn cancel(home: &Home, target: Option<&str>) -> Result<String, String> {
    let id = clean_id(target)?;
    let mut reminders = load(home).map_err(|err| err.to_string())?;
    let before = reminders.len();
    reminders.retain(|item| item.id != id);
    if reminders.len() == before {
        return Err(format!("no reminder named {id}"));
    }
    save(home, &reminders).map_err(|err| err.to_string())?;
    Ok(format!("cancelled {id}"))
}

pub fn due_unfired(home: &Home, now: u64) -> Result<Vec<Reminder>, StateError> {
    Ok(load(home)?
        .into_iter()
        .filter(|item| !item.fired && item.due_unix <= now)
        .collect())
}

pub fn mark_fired(home: &Home, id: &str) -> Result<(), StateError> {
    let mut reminders = load(home)?;
    if let Some(item) = reminders.iter_mut().find(|item| item.id == id) {
        item.fired = true;
    }
    save(home, &reminders)
}

pub fn open_count(home: &Home) -> usize {
    load(home)
        .map(|items| items.into_iter().filter(|item| !item.fired).count())
        .unwrap_or(0)
}

fn parse_when(raw: &str) -> Result<(u64, String), String> {
    let mut parts = raw.splitn(2, char::is_whitespace);
    let first = parts.next().unwrap_or("").trim();
    let rest = parts.next().unwrap_or("").trim();
    if first.is_empty() || rest.is_empty() {
        return Err("reminder text must start with a time, then the message".into());
    }
    let now = now_unix();
    let due = if let Some(seconds) = first
        .strip_suffix('s')
        .and_then(|value| value.parse::<u64>().ok())
    {
        now.saturating_add(seconds)
    } else if let Some(minutes) = first
        .strip_suffix('m')
        .and_then(|value| value.parse::<u64>().ok())
    {
        now.saturating_add(minutes.saturating_mul(60))
    } else if let Some(hours) = first
        .strip_suffix('h')
        .and_then(|value| value.parse::<u64>().ok())
    {
        now.saturating_add(hours.saturating_mul(3600))
    } else if let Ok(number) = first.parse::<u64>() {
        if number >= 1_000_000_000 {
            number
        } else {
            now.saturating_add(number.saturating_mul(60))
        }
    } else {
        return Err("reminder time must be unix, minutes, or 10s, 5m, or 1h".into());
    };
    if rest.len() > 500 {
        return Err("reminder message is too long".into());
    }
    Ok((due, rest.into()))
}

fn clean_id(target: Option<&str>) -> Result<String, String> {
    let id = target.unwrap_or("").trim();
    if id.is_empty() || id.len() > 64 {
        return Err("reminder name is required".into());
    }
    if !id
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
    {
        return Err("reminder name is invalid".into());
    }
    Ok(id.to_string())
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_a_minute_reminder() {
        let root = std::env::temp_dir().join(format!("useless-remind-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("mind")).unwrap();
        let home = Home::new(&root);
        let reply = set(&home, Some("tea"), Some("1m boil the kettle")).unwrap();
        assert!(reply.contains("tea"), "{reply}");
        let listed = list(&home).unwrap();
        assert!(listed.contains("boil the kettle"), "{listed}");
        cancel(&home, Some("tea")).unwrap();
        let _ = fs::remove_dir_all(&root);
    }
}
