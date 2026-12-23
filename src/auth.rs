use crate::state::Home;
use sha2::{Digest, Sha256};
use std::fs;

pub fn enable(home: &Home) -> Result<String, String> {
    if home.guest.is_some() {
        return Err("a guest cannot set caller authentication".into());
    }
    let pass = passphrase(home)?;
    let salt = hex::encode(rand::random::<[u8; 16]>());
    let hash = hash_pass(&salt, &pass);
    fs::create_dir_all(home.secrets_dir()).map_err(|err| err.to_string())?;
    crate::state::write_private(
        &home.secrets_dir().join("auth.hash"),
        &format!("{salt}:{hash}"),
    )
    .map_err(|err| err.to_string())?;
    Ok("caller authentication is on".into())
}

pub fn status(home: &Home) -> Result<String, String> {
    if enabled(home) {
        Ok("caller authentication is on".into())
    } else {
        Ok("caller authentication is off".into())
    }
}

pub fn enabled(home: &Home) -> bool {
    home.secrets_dir().join("auth.hash").exists()
}

pub fn check(home: &Home, offered: &str) -> bool {
    if !enabled(home) {
        return true;
    }
    let Ok(raw) = fs::read_to_string(home.secrets_dir().join("auth.hash")) else {
        return false;
    };
    let Some((salt, expected)) = raw.trim().split_once(':') else {
        return false;
    };
    hash_pass(salt, offered) == expected
}

pub fn listen_is_public(listen: &str) -> bool {
    let host = listen
        .rsplit_once(':')
        .map(|(host, _)| host.trim_matches(|ch| ch == '[' || ch == ']'))
        .unwrap_or(listen);
    !(host == "127.0.0.1" || host == "localhost" || host == "::1")
}

pub fn required(home: &Home, listen: &str) -> bool {
    enabled(home) || listen_is_public(listen)
}

pub fn token_path(home: &Home) -> std::path::PathBuf {
    home.secrets_dir().join("web.token")
}

pub fn callers_path(home: &Home) -> std::path::PathBuf {
    home.secrets_dir().join("callers.json")
}

pub fn issue_caller(home: &Home, name: &str) -> Result<String, String> {
    if home.guest.is_some() {
        return Err("a guest cannot issue a caller token".into());
    }
    let name = clean_caller_name(name)?;
    if !enabled(home) {
        return Err("turn caller authentication on before issuing a caller token".into());
    }
    let token = hex::encode(rand::random::<[u8; 16]>());
    let mut callers = load_records(home);
    let enrollment = callers
        .get(&name)
        .map(|record| record.id.clone())
        .unwrap_or_else(|| format!("enr-{}", hex::encode(rand::random::<[u8; 8]>())));
    callers.insert(
        name.clone(),
        CallerRecord {
            token: token.clone(),
            id: enrollment,
        },
    );
    save_records(home, &callers)?;
    Ok(format!("caller {name} token {token}"))
}

fn save_records(
    home: &Home,
    callers: &std::collections::BTreeMap<String, CallerRecord>,
) -> Result<(), String> {
    fs::create_dir_all(home.secrets_dir()).map_err(|err| err.to_string())?;
    crate::state::write_private(
        &callers_path(home),
        &serde_json::to_string(callers).map_err(|err| err.to_string())?,
    )
    .map_err(|err| err.to_string())
}

pub fn list_callers(home: &Home) -> Result<String, String> {
    if home.guest.is_some() {
        return Err("a guest cannot list caller tokens".into());
    }
    let names: Vec<String> = load_records(home).into_keys().collect();
    serde_json::to_string_pretty(&names).map_err(|err| err.to_string())
}

pub fn revoke_caller(home: &Home, name: &str) -> Result<String, String> {
    if home.guest.is_some() {
        return Err("a guest cannot revoke a caller token".into());
    }
    let name = clean_caller_name(name)?;
    let mut callers = load_records(home);
    if callers.remove(&name).is_none() {
        return Err(format!("no caller named {name}"));
    }
    save_records(home, &callers)?;
    Ok(format!("revoked caller {name}"))
}

pub fn token_accepted(home: &Home, offered: &str) -> bool {
    if offered.is_empty() {
        return false;
    }
    if let Ok(expected) = ensure_web_token(home) {
        if offered == expected {
            return true;
        }
    }
    load_records(home)
        .values()
        .any(|record| record.token == offered)
}

pub fn caller_name(home: &Home, offered: &str) -> Option<String> {
    load_records(home)
        .into_iter()
        .find(|(_, record)| record.token == offered)
        .map(|(name, _)| name)
}

pub fn enrollment_id(home: &Home, offered: &str) -> Option<String> {
    load_records(home)
        .into_iter()
        .find(|(_, record)| record.token == offered)
        .map(|(_, record)| record.id)
}

pub fn named_token(home: &Home, offered: &str) -> bool {
    enrollment_id(home, offered).is_some()
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct CallerRecord {
    token: String,
    id: String,
}

fn clean_caller_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.len() > 64 {
        return Err("caller name is required".into());
    }
    if !name
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
    {
        return Err("caller name is invalid".into());
    }
    Ok(name.to_string())
}

fn load_records(home: &Home) -> std::collections::BTreeMap<String, CallerRecord> {
    let Ok(raw) = fs::read_to_string(callers_path(home)) else {
        return Default::default();
    };
    if let Ok(records) = serde_json::from_str::<std::collections::BTreeMap<String, CallerRecord>>(&raw)
    {
        return records;
    }
    let Ok(legacy) = serde_json::from_str::<std::collections::BTreeMap<String, String>>(&raw) else {
        return Default::default();
    };
    legacy
        .into_iter()
        .map(|(name, token)| {
            (
                name,
                CallerRecord {
                    token,
                    id: format!("enr-{}", hex::encode(rand::random::<[u8; 8]>())),
                },
            )
        })
        .collect()
}

pub fn ensure_web_token(home: &Home) -> Result<String, String> {
    let path = token_path(home);
    if path.exists() {
        return fs::read_to_string(path)
            .map(|value| value.trim().to_string())
            .map_err(|err| err.to_string());
    }
    let token = hex::encode(rand::random::<[u8; 16]>());
    crate::state::write_private(&path, &token).map_err(|err| err.to_string())?;
    Ok(token)
}

fn passphrase(home: &Home) -> Result<String, String> {
    if let Ok(value) = std::env::var("USELESS_AUTH_PASSPHRASE") {
        if !value.trim().is_empty() {
            return Ok(value);
        }
    }
    if let Ok(value) = fs::read_to_string(home.secrets_dir().join("auth.pass")) {
        if !value.trim().is_empty() {
            return Ok(value.trim().to_string());
        }
    }
    Err("set USELESS_AUTH_PASSPHRASE or store the caller passphrase with secret.ask".into())
}

fn hash_pass(salt: &str, pass: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(salt.as_bytes());
    hasher.update(pass.as_bytes());
    hex::encode(hasher.finalize())
}
