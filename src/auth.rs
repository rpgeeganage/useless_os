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

pub fn token_path(home: &Home) -> std::path::PathBuf {
    home.secrets_dir().join("web.token")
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
