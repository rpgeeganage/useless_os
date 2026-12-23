use crate::state::Home;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::fs;
use std::process::{Command, Stdio};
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

pub fn setup(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    if home.guest.is_some() {
        return Err("a guest cannot set internet mail".into());
    }
    let host = target.unwrap_or("").trim();
    let raw = text.unwrap_or("").trim();
    if host.is_empty() || raw.is_empty() {
        return Err("smtp host, user, and from address are required".into());
    }
    let mut parts = raw.split_whitespace();
    let user = parts.next().unwrap_or("");
    let from = parts.next().unwrap_or(user);
    if user.is_empty() || from.is_empty() {
        return Err("smtp user and from address are required".into());
    }
    fs_write_smtp(home, host, user, from)?;
    Ok(format!("internet mail is ready for {from}"))
}

pub fn status(home: &Home) -> Result<String, String> {
    if home.guest.is_some() {
        return Err("a guest cannot read internet mail settings".into());
    }
    match load_smtp(home) {
        Ok(smtp) => serde_json::to_string_pretty(&serde_json::json!({
            "ready": true,
            "host": smtp.host,
            "user": smtp.user,
            "from": smtp.from,
            "password_stored": crate::secret::stored(home, "smtp"),
        }))
        .map_err(|err| err.to_string()),
        Err(_) => Ok(serde_json::to_string_pretty(&serde_json::json!({
            "ready": false,
            "password_stored": crate::secret::stored(home, "smtp"),
        }))
        .map_err(|err| err.to_string())?),
    }
}

pub fn send(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    let recipient = target.unwrap_or("").trim();
    if recipient.is_empty() || recipient.len() > 128 {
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
    if recipient.contains('@') {
        return send_internet(home, recipient, subject, body);
    }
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

fn send_internet(
    home: &Home,
    recipient: &str,
    subject: &str,
    body: &str,
) -> Result<String, String> {
    if home.root.join("mail.stub").exists() {
        fs::create_dir_all(home.mind_dir()).map_err(|err| err.to_string())?;
        fs::write(
            home.mind_dir().join("mail.outbox"),
            format!("to: {recipient}\nsubject: {subject}\n\n{body}\n"),
        )
        .map_err(|err| err.to_string())?;
        return Ok(format!("sent internet mail to {recipient}"));
    }
    let smtp = load_smtp(home)?;
    let pass = fs::read_to_string(home.secrets_dir().join("smtp.pass")).unwrap_or_default();
    if pass.trim().is_empty() {
        return Err("set the smtp password with secret.ask smtp".into());
    }
    let message = format!(
        "From: {}\nTo: {recipient}\nSubject: {subject}\n\n{body}\n",
        smtp.from
    );
    let tmp = home.mind_dir().join("mail.smtp");
    fs::write(&tmp, message).map_err(|err| err.to_string())?;
    let url = smtp_url(&smtp.host);
    let output = Command::new("curl")
        .args([
            "-fsSL",
            "--max-time",
            "20",
            "--url",
            &url,
            "--mail-from",
            &smtp.from,
            "--mail-rcpt",
            recipient,
            "--user",
            &format!("{}:{}", smtp.user, pass.trim()),
            "--upload-file",
        ])
        .arg(&tmp)
        .stdin(Stdio::null())
        .output()
        .map_err(|err| err.to_string())?;
    let _ = fs::remove_file(&tmp);
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(format!("sent internet mail to {recipient}"))
}

#[derive(Deserialize, Serialize)]
struct Smtp {
    host: String,
    user: String,
    from: String,
}

fn fs_write_smtp(home: &Home, host: &str, user: &str, from: &str) -> Result<(), String> {
    fs::create_dir_all(home.secrets_dir()).map_err(|err| err.to_string())?;
    let smtp = Smtp {
        host: host.into(),
        user: user.into(),
        from: from.into(),
    };
    crate::state::write_private(
        &home.secrets_dir().join("smtp.json"),
        &serde_json::to_string(&smtp).map_err(|err| err.to_string())?,
    )
    .map_err(|err| err.to_string())
}

fn smtp_url(host: &str) -> String {
    if host.contains("://") {
        host.to_string()
    } else {
        format!("smtps://{host}")
    }
}

fn load_smtp(home: &Home) -> Result<Smtp, String> {
    let raw = fs::read_to_string(home.secrets_dir().join("smtp.json"))
        .map_err(|_| "set internet mail with mail.setup first".to_string())?;
    serde_json::from_str(&raw).map_err(|err| err.to_string())
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}
