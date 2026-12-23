use crate::state::Home;
use rusqlite::params;
use serde::Serialize;
use std::process::{Command, Stdio};

#[derive(Serialize)]
struct Peer {
    name: String,
    addr: String,
}

pub fn add(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    if home.guest.is_some() {
        return Err("a guest cannot manage peer devices".into());
    }
    let name = target.unwrap_or("").trim();
    let addr = text.unwrap_or("").trim();
    if name.is_empty() || addr.is_empty() {
        return Err("peer name and address are required".into());
    }
    if !(addr.starts_with("http://") || addr.starts_with("https://")) {
        return Err("peer address must be http or https".into());
    }
    let conn = crate::store::open(home).map_err(|err| err.to_string())?;
    conn.execute(
        "INSERT INTO peers(name, addr) VALUES(?1, ?2)
         ON CONFLICT(name) DO UPDATE SET addr=excluded.addr",
        params![name, addr],
    )
    .map_err(|err| err.to_string())?;
    Ok(format!("added peer {name}"))
}

pub fn list(home: &Home) -> Result<String, String> {
    if home.guest.is_some() {
        return Err("a guest cannot manage peer devices".into());
    }
    let conn = crate::store::open(home).map_err(|err| err.to_string())?;
    let mut stmt = conn
        .prepare("SELECT name, addr FROM peers ORDER BY name")
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(Peer {
                name: row.get(0)?,
                addr: row.get(1)?,
            })
        })
        .map_err(|err| err.to_string())?;
    let mut peers = Vec::new();
    for row in rows {
        peers.push(row.map_err(|err| err.to_string())?);
    }
    serde_json::to_string_pretty(&peers).map_err(|err| err.to_string())
}

pub fn ping(home: &Home, target: Option<&str>) -> Result<String, String> {
    if home.guest.is_some() {
        return Err("a guest cannot manage peer devices".into());
    }
    let name = target.unwrap_or("").trim();
    let conn = crate::store::open(home).map_err(|err| err.to_string())?;
    let addr: String = conn
        .query_row(
            "SELECT addr FROM peers WHERE name = ?1",
            params![name],
            |row| row.get(0),
        )
        .map_err(|_| format!("no peer named {name}"))?;
    if home.root.join("peer.stub").exists() {
        return Ok(format!("peer {name} is reachable"));
    }
    let output = Command::new("curl")
        .args(["-fsSL", "--max-time", "5"])
        .arg(format!("{}/api/hello", addr.trim_end_matches('/')))
        .stdin(Stdio::null())
        .output()
        .map_err(|err| err.to_string())?;
    if output.status.success() {
        Ok(format!("peer {name} is reachable"))
    } else {
        Err(format!("peer {name} did not answer"))
    }
}
