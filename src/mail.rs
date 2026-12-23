use crate::state::Home;
use rusqlite::params;
use serde::Serialize;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Serialize)]
pub struct Letter {
    pub id: String,
    pub sender: String,
    pub recipient: String,
    pub subject: String,
    pub body: String,
    pub unix: u64,
    pub seen: bool,
}

pub fn send(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    let recipient = target.unwrap_or("").trim();
    if recipient.is_empty() || recipient.len() > 64 {
        return Err("mail recipient is required".into());
    }
    let raw = text.unwrap_or("").trim();
    if raw.is_empty() {
        return Err("mail text is required".into());
    }
    let (subject, body) = match raw.split_once('\n') {
        Some((subject, body)) => (subject.trim(), body.trim()),
        None => (raw, raw),
    };
    let sender = home.guest.clone().unwrap_or_else(|| "owner".into());
    let id = format!("m{}-{}", now_unix(), hex::encode(rand::random::<[u8; 4]>()));
    let conn = crate::store::open(home).map_err(|err| err.to_string())?;
    conn.execute(
        "INSERT INTO mail(id, sender, recipient, subject, body, unix, seen)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, 0)",
        params![id, sender, recipient, subject, body, now_unix() as i64],
    )
    .map_err(|err| err.to_string())?;
    deliver_guest(home, recipient, &sender, subject, body)?;
    Ok(format!("sent {id} to {recipient}"))
}

pub fn list(home: &Home) -> Result<String, String> {
    serde_json::to_string_pretty(&load(home)?).map_err(|err| err.to_string())
}

pub fn read(home: &Home, target: Option<&str>) -> Result<String, String> {
    let id = target.unwrap_or("").trim();
    if id.is_empty() {
        return Err("mail id is required".into());
    }
    let conn = crate::store::open(home).map_err(|err| err.to_string())?;
    conn.execute("UPDATE mail SET seen = 1 WHERE id = ?1", params![id])
        .map_err(|err| err.to_string())?;
    let letter = load(home)?
        .into_iter()
        .find(|letter| letter.id == id)
        .ok_or_else(|| format!("no mail named {id}"))?;
    serde_json::to_string_pretty(&letter).map_err(|err| err.to_string())
}

pub fn delete(home: &Home, target: Option<&str>) -> Result<String, String> {
    let id = target.unwrap_or("").trim();
    let conn = crate::store::open(home).map_err(|err| err.to_string())?;
    let changed = conn
        .execute("DELETE FROM mail WHERE id = ?1", params![id])
        .map_err(|err| err.to_string())?;
    if changed == 0 {
        return Err(format!("no mail named {id}"));
    }
    Ok(format!("deleted {id}"))
}

fn deliver_guest(
    home: &Home,
    recipient: &str,
    sender: &str,
    subject: &str,
    body: &str,
) -> Result<(), String> {
    if recipient == "owner" || home.guest.as_deref() == Some(recipient) {
        return Ok(());
    }
    let guests = home.load_guests().map_err(|err| err.to_string())?;
    if !guests.iter().any(|guest| guest.name == recipient) {
        return Ok(());
    }
    let guest = Home::for_guest(&home.root, recipient);
    let conn = crate::store::open(&guest).map_err(|err| err.to_string())?;
    let id = format!(
        "m{}-{}-{}",
        now_unix(),
        sender,
        hex::encode(rand::random::<[u8; 4]>())
    );
    conn.execute(
        "INSERT OR REPLACE INTO mail(id, sender, recipient, subject, body, unix, seen)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, 0)",
        params![id, sender, recipient, subject, body, now_unix() as i64],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

fn load(home: &Home) -> Result<Vec<Letter>, String> {
    let conn = crate::store::open(home).map_err(|err| err.to_string())?;
    let mut stmt = conn
        .prepare("SELECT id, sender, recipient, subject, body, unix, seen FROM mail ORDER BY unix")
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(Letter {
                id: row.get(0)?,
                sender: row.get(1)?,
                recipient: row.get(2)?,
                subject: row.get(3)?,
                body: row.get(4)?,
                unix: row.get::<_, i64>(5)? as u64,
                seen: row.get::<_, i64>(6)? != 0,
            })
        })
        .map_err(|err| err.to_string())?;
    let mut letters = Vec::new();
    for row in rows {
        letters.push(row.map_err(|err| err.to_string())?);
    }
    Ok(letters)
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}
