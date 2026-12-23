use crate::state::Home;
use rusqlite::params;
use serde::Serialize;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Serialize)]
pub struct Event {
    pub id: String,
    pub due_unix: u64,
    pub title: String,
    pub fired: bool,
}

pub fn add(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    let id = clean_id(target)?;
    let raw = text.unwrap_or("").trim();
    let (due, title) = parse_when(raw)?;
    let conn = crate::store::open(home).map_err(|err| err.to_string())?;
    conn.execute(
        "INSERT INTO calendar(id, due_unix, title, fired) VALUES(?1, ?2, ?3, 0)
         ON CONFLICT(id) DO UPDATE SET due_unix=excluded.due_unix, title=excluded.title, fired=0",
        params![id, due as i64, title],
    )
    .map_err(|err| err.to_string())?;
    Ok(format!("calendar {id} due at {due}"))
}

pub fn list(home: &Home) -> Result<String, String> {
    serde_json::to_string_pretty(&load(home)?).map_err(|err| err.to_string())
}

pub fn cancel(home: &Home, target: Option<&str>) -> Result<String, String> {
    let id = clean_id(target)?;
    let conn = crate::store::open(home).map_err(|err| err.to_string())?;
    let changed = conn
        .execute("DELETE FROM calendar WHERE id = ?1", params![id])
        .map_err(|err| err.to_string())?;
    if changed == 0 {
        return Err(format!("no calendar event named {id}"));
    }
    Ok(format!("cancelled {id}"))
}

pub fn due_unfired(home: &Home, now: u64) -> Result<Vec<Event>, String> {
    Ok(load(home)?
        .into_iter()
        .filter(|event| !event.fired && event.due_unix <= now)
        .collect())
}

pub fn mark_fired(home: &Home, id: &str) -> Result<(), String> {
    let conn = crate::store::open(home).map_err(|err| err.to_string())?;
    conn.execute("UPDATE calendar SET fired = 1 WHERE id = ?1", params![id])
        .map_err(|err| err.to_string())?;
    Ok(())
}

fn load(home: &Home) -> Result<Vec<Event>, String> {
    let conn = crate::store::open(home).map_err(|err| err.to_string())?;
    let mut stmt = conn
        .prepare("SELECT id, due_unix, title, fired FROM calendar ORDER BY due_unix")
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(Event {
                id: row.get(0)?,
                due_unix: row.get::<_, i64>(1)? as u64,
                title: row.get(2)?,
                fired: row.get::<_, i64>(3)? != 0,
            })
        })
        .map_err(|err| err.to_string())?;
    let mut events = Vec::new();
    for row in rows {
        events.push(row.map_err(|err| err.to_string())?);
    }
    Ok(events)
}

fn parse_when(raw: &str) -> Result<(u64, String), String> {
    let mut parts = raw.splitn(2, char::is_whitespace);
    let first = parts.next().unwrap_or("").trim();
    let rest = parts.next().unwrap_or("").trim();
    if first.is_empty() || rest.is_empty() {
        return Err("calendar text must start with a time, then the title".into());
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
        return Err("calendar time must be unix, minutes, or 10s, 5m, or 1h".into());
    };
    Ok((due, rest.into()))
}

fn clean_id(target: Option<&str>) -> Result<String, String> {
    let id = target.unwrap_or("").trim();
    if id.is_empty() || id.len() > 64 {
        return Err("calendar name is required".into());
    }
    if !id
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
    {
        return Err("calendar name is invalid".into());
    }
    Ok(id.to_string())
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}
