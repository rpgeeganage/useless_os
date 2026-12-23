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

pub fn login(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    if home.guest.is_some() {
        return Err("a guest cannot manage peer devices".into());
    }
    let name = target.unwrap_or("").trim();
    let pass = text.unwrap_or("").trim();
    if name.is_empty() || pass.is_empty() {
        return Err("peer name and passphrase are required".into());
    }
    let addr = peer_addr(home, name)?;
    if home.root.join("peer.stub").exists() {
        store_token(home, name, "stub-token")?;
        return Ok(format!("logged in to peer {name}"));
    }
    let caller = local_caller_name();
    let payload = format!(
        "{{\"passphrase\":{},\"caller\":{}}}",
        json_string(pass),
        json_string(&caller)
    );
    let output = Command::new("curl")
        .args([
            "-fsSL",
            "--max-time",
            "8",
            "-H",
            "Content-Type: application/json",
        ])
        .arg("-d")
        .arg(payload)
        .arg(format!("{}/api/login", addr.trim_end_matches('/')))
        .stdin(Stdio::null())
        .output()
        .map_err(|err| err.to_string())?;
    if !output.status.success() {
        return Err(format!("peer {name} login failed"));
    }
    let body = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(&body).map_err(|err| err.to_string())?;
    let token = parsed
        .get("token")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    if token.is_empty() {
        return Err(format!("peer {name} did not return a token"));
    }
    store_token(home, name, token)?;
    Ok(format!("logged in to peer {name}"))
}

pub fn tell(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    if home.guest.is_some() {
        return Err("a guest cannot manage peer devices".into());
    }
    let name = target.unwrap_or("").trim();
    let prompt = text.unwrap_or("").trim();
    if name.is_empty() || prompt.is_empty() {
        return Err("peer name and prompt are required".into());
    }
    if home.root.join("peer.stub").exists() {
        return Ok(format!("peer {name} heard: {prompt}"));
    }
    let addr = peer_addr(home, name)?;
    let token = load_token(home, name);
    if let Ok(reply) = tell_a2a(&addr, token.as_deref(), prompt) {
        return Ok(reply);
    }
    tell_turn(&addr, token.as_deref(), prompt)
        .map_err(|_| format!("peer {name} did not take the prompt"))
}

fn tell_a2a(addr: &str, token: Option<&str>, prompt: &str) -> Result<String, String> {
    let payload = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "SendMessage",
        "params": {
            "message": {
                "role": "ROLE_USER",
                "parts": [{ "text": prompt }]
            }
        }
    });
    let mut command = Command::new("curl");
    command.args([
        "-fsSL",
        "--max-time",
        "900",
        "-H",
        "Content-Type: application/json",
    ]);
    if let Some(token) = token {
        command.args(["-H", &format!("Authorization: Bearer {token}")]);
    }
    let output = command
        .arg("-d")
        .arg(payload.to_string())
        .arg(format!("{}/a2a", addr.trim_end_matches('/')))
        .stdin(Stdio::null())
        .output()
        .map_err(|err| err.to_string())?;
    if !output.status.success() {
        return Err("a2a failed".into());
    }
    let body = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(&body).map_err(|err| err.to_string())?;
    parsed
        .pointer("/result/task/artifacts/0/parts/0/text")
        .and_then(|value| value.as_str())
        .or_else(|| {
            parsed
                .pointer("/result/task/history/1/parts/0/text")
                .and_then(|value| value.as_str())
        })
        .map(|value| value.to_string())
        .ok_or_else(|| "a2a reply missing".into())
}

fn tell_turn(addr: &str, token: Option<&str>, prompt: &str) -> Result<String, String> {
    let mut command = Command::new("curl");
    command.args([
        "-fsSL",
        "--max-time",
        "900",
        "-H",
        "Content-Type: application/json",
    ]);
    if let Some(token) = token {
        command.args(["-H", &format!("Authorization: Bearer {token}")]);
    }
    let output = command
        .arg("-d")
        .arg(format!("{{\"text\":{}}}", json_string(prompt)))
        .arg(format!("{}/api/turn", addr.trim_end_matches('/')))
        .stdin(Stdio::null())
        .output()
        .map_err(|err| err.to_string())?;
    if !output.status.success() {
        return Err("turn failed".into());
    }
    let body = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(&body).unwrap_or(serde_json::json!({}));
    Ok(parsed
        .get("reply")
        .and_then(|value| value.as_str())
        .unwrap_or(body.trim())
        .to_string())
}

pub fn status(home: &Home, target: Option<&str>) -> Result<String, String> {
    if home.guest.is_some() {
        return Err("a guest cannot manage peer devices".into());
    }
    let name = target.unwrap_or("").trim();
    if home.root.join("peer.stub").exists() {
        return Ok(format!("{{\"peer\":\"{name}\",\"hello\":true}}"));
    }
    let addr = peer_addr(home, name)?;
    let output = Command::new("curl")
        .args(["-fsSL", "--max-time", "5"])
        .arg(format!("{}/api/hello", addr.trim_end_matches('/')))
        .stdin(Stdio::null())
        .output()
        .map_err(|err| err.to_string())?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    } else {
        Err(format!("peer {name} did not answer"))
    }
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

fn peer_addr(home: &Home, name: &str) -> Result<String, String> {
    let conn = crate::store::open(home).map_err(|err| err.to_string())?;
    conn.query_row(
        "SELECT addr FROM peers WHERE name = ?1",
        params![name],
        |row| row.get(0),
    )
    .map_err(|_| format!("no peer named {name}"))
}

fn token_path(home: &Home) -> std::path::PathBuf {
    home.secrets_dir().join("peer.tokens")
}

fn store_token(home: &Home, name: &str, token: &str) -> Result<(), String> {
    let mut tokens = load_tokens(home);
    tokens.insert(name.to_string(), token.to_string());
    fs_write_tokens(home, &tokens)
}

fn load_token(home: &Home, name: &str) -> Option<String> {
    load_tokens(home).get(name).cloned()
}

fn load_tokens(home: &Home) -> std::collections::BTreeMap<String, String> {
    std::fs::read_to_string(token_path(home))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn fs_write_tokens(
    home: &Home,
    tokens: &std::collections::BTreeMap<String, String>,
) -> Result<(), String> {
    std::fs::create_dir_all(home.secrets_dir()).map_err(|err| err.to_string())?;
    crate::state::write_private(
        &token_path(home),
        &serde_json::to_string(tokens).map_err(|err| err.to_string())?,
    )
    .map_err(|err| err.to_string())
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".into())
}

fn local_caller_name() -> String {
    let raw = crate::observe::hostname();
    let mut cleaned: String = raw
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '-'
            }
        })
        .collect();
    cleaned = cleaned.trim_matches('-').to_string();
    if cleaned.is_empty() {
        cleaned = "device".into();
    }
    let mut name = format!("peer-{cleaned}");
    if name.len() > 64 {
        name.truncate(64);
        name = name.trim_end_matches('-').to_string();
    }
    name
}
