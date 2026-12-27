use crate::state::Home;
use rusqlite::params;
use serde::Serialize;
use std::io::{Seek, Write};
use std::process::{Command, Stdio};
use std::time::Duration;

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
    let body = private_peer_post(
        &format!("{}/api/login", addr.trim_end_matches('/')),
        payload.as_bytes(),
        None,
        8,
    )
    .map_err(|_| format!("peer {name} login failed"))?;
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
    tell_a2a(&addr, token.as_deref(), prompt)
        .map_err(|err| format!("peer {name} did not take the prompt: {err}"))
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
    if let Some(token) = token {
        if token.is_empty() || !token.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("invalid peer token".into());
        }
    }
    let body = private_peer_post(
        &format!("{}/a2a", addr.trim_end_matches('/')),
        payload.to_string().as_bytes(),
        token,
        900,
    )?;
    let parsed: serde_json::Value =
        serde_json::from_str(&body).map_err(|_| "a2a reply malformed".to_string())?;
    if parsed.get("error").is_some() {
        return Err("a2a failed".into());
    }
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
        .args(["-fsS", "--max-redirs", "0", "--max-time", "5"])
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
        .args(["-fsS", "--max-redirs", "0", "--max-time", "5"])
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

fn private_peer_post(
    url: &str,
    body: &[u8],
    token: Option<&str>,
    timeout: u64,
) -> Result<String, String> {
    let mut input = tempfile::tempfile().map_err(|err| err.to_string())?;
    input.write_all(body).map_err(|err| err.to_string())?;
    input.rewind().map_err(|err| err.to_string())?;
    let mut headers = tempfile::NamedTempFile::new().map_err(|err| err.to_string())?;
    writeln!(headers, "Content-Type: application/json").map_err(|err| err.to_string())?;
    if let Some(token) = token {
        writeln!(headers, "Authorization: Bearer {token}").map_err(|err| err.to_string())?;
    }
    headers.flush().map_err(|err| err.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(headers.path(), std::fs::Permissions::from_mode(0o600))
            .map_err(|err| err.to_string())?;
    }
    let mut command = Command::new(crate::process::curl_program());
    command.env_clear().env("PATH", "/usr/bin:/bin").args([
        "--disable",
        "--silent",
        "--show-error",
        "--fail",
        "--noproxy",
        "*",
        "--max-redirs",
        "0",
        "--max-time",
        &timeout.to_string(),
        "--header",
        &format!("@{}", headers.path().display()),
        "--data-binary",
        "@-",
        "--url",
        url,
    ]);
    let raw = crate::process::worker_output(
        command,
        Duration::from_secs(timeout.saturating_add(1)),
        65536,
        input.into(),
    )
    .map_err(|_| "a2a failed".to_string())?;
    drop(headers);
    Ok(raw)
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

#[cfg(test)]
mod tests {
    use super::{add, store_token, tell};
    use std::fs;
    use std::path::{Path, PathBuf};

    fn curl_lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        LOCK.lock().unwrap()
    }

    fn install_fake_curl(dir: &Path, reply: &str, fail: bool) -> PathBuf {
        let path = dir.join("fake-curl");
        let log = dir.join("curl-log");
        fs::create_dir_all(&log).unwrap();
        let body = if fail {
            "#!/usr/bin/env python3\nimport pathlib, sys\npathlib.Path(__file__).with_name('curl-log').joinpath('argv.txt').write_text('\\n'.join(sys.argv))\nsys.stdin.read()\nsys.exit(1)\n".to_string()
        } else {
            format!(
                "#!/usr/bin/env python3\nimport pathlib, sys\nroot = pathlib.Path(__file__).with_name('curl-log')\nroot.joinpath('argv.txt').write_text('\\n'.join(sys.argv))\nroot.joinpath('stdin.txt').write_text(sys.stdin.read())\nheaders = ''\nfor i, arg in enumerate(sys.argv):\n    if arg == '--header' and i + 1 < len(sys.argv) and sys.argv[i+1].startswith('@'):\n        headers = pathlib.Path(sys.argv[i+1][1:]).read_text()\nroot.joinpath('headers.txt').write_text(headers)\nprint({reply:?})\n"
            )
        };
        fs::write(&path, body).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        }
        path
    }

    fn peer_home() -> (tempfile::TempDir, crate::state::Home) {
        let dir = tempfile::tempdir().unwrap();
        let home = crate::state::Home::new(dir.path());
        home.ensure_layout().unwrap();
        add(&home, Some("lab"), Some("http://127.0.0.1:9")).unwrap();
        (dir, home)
    }

    #[test]
    fn uos_h04_authenticated_and_plain_sends_keep_secrets_out_of_argv() {
        let _guard = curl_lock();
        let artifact = r#"{"result":{"task":{"artifacts":[{"parts":[{"text":"artifact-ok"}]}]}}}"#;
        let history = r#"{"result":{"task":{"history":[{},{"parts":[{"text":"history-ok"}]}]}}}"#;
        let (dir, home) = peer_home();
        let curl = install_fake_curl(dir.path(), artifact, false);
        crate::process::set_test_curl(Some(curl.into()));
        let plain = tell(&home, Some("lab"), Some("PROMPT-H04")).unwrap();
        assert_eq!(plain, "artifact-ok");
        let argv = fs::read_to_string(dir.path().join("curl-log/argv.txt")).unwrap();
        let stdin = fs::read_to_string(dir.path().join("curl-log/stdin.txt")).unwrap();
        assert!(stdin.contains("PROMPT-H04"));
        assert!(!argv.contains("PROMPT-H04"));
        store_token(&home, "lab", "synth-peer-token").unwrap();
        let curl = install_fake_curl(dir.path(), history, false);
        crate::process::set_test_curl(Some(curl.into()));
        let authed = tell(&home, Some("lab"), Some("PROMPT-H04-AUTH")).unwrap();
        crate::process::set_test_curl(None);
        assert_eq!(authed, "history-ok");
        let argv = fs::read_to_string(dir.path().join("curl-log/argv.txt")).unwrap();
        let headers = fs::read_to_string(dir.path().join("curl-log/headers.txt")).unwrap();
        assert!(headers.contains("synth-peer-token"));
        assert!(!argv.contains("synth-peer-token") && !argv.contains("PROMPT-H04-AUTH"));
    }

    #[test]
    fn uos_h04_invalid_header_and_failed_response_leave_no_secrets() {
        let _guard = curl_lock();
        let (dir, home) = peer_home();
        store_token(&home, "lab", "bad\ntoken").unwrap();
        let curl = install_fake_curl(dir.path(), "{}", false);
        crate::process::set_test_curl(Some(curl.into()));
        let denied = tell(&home, Some("lab"), Some("PROMPT-H04"));
        assert!(denied.unwrap_err().contains("invalid peer token"));
        assert!(!dir.path().join("curl-log/argv.txt").exists());
        store_token(&home, "lab", "synth-peer-token").unwrap();
        let fail = install_fake_curl(dir.path(), "{}", true);
        crate::process::set_test_curl(Some(fail.into()));
        let failed = tell(&home, Some("lab"), Some("FAIL-PROMPT-H04"));
        crate::process::set_test_curl(None);
        let err = failed.unwrap_err();
        assert!(!err.contains("FAIL-PROMPT-H04") && !err.contains("synth-peer-token"));
    }
}
