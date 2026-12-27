use crate::state::Home;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;

pub fn enroll_local(home: &Home, callers: &[String]) -> Result<String, String> {
    if home.guest.is_some() {
        return Err("a guest cannot enroll callers".into());
    }
    if !enabled(home) {
        enable(home)?;
    }
    let mut issued = Vec::new();
    for name in callers {
        let issued_line = issue_caller(home, name)?;
        let token = issued_line
            .rsplit_once(" token ")
            .map(|(_, value)| value.trim())
            .filter(|value| !value.is_empty())
            .unwrap_or(issued_line.as_str());
        issued.push(format!("{name}:{token}"));
    }
    Ok(format!(
        "enrolled {} caller(s). Tokens stay on this console.\n{}",
        issued.len(),
        issued.join("\n")
    ))
}

pub fn revoke_local(home: &Home, name: &str) -> Result<String, String> {
    if home.guest.is_some() {
        return Err("a guest cannot revoke callers".into());
    }
    revoke_caller(home, name)
}

pub fn enable(home: &Home) -> Result<String, String> {
    if home.guest.is_some() {
        return Err("a guest cannot set caller authentication".into());
    }
    let pass = passphrase(home)?;
    fs::create_dir_all(home.secrets_dir()).map_err(|err| err.to_string())?;
    crate::state::write_private(&home.secrets_dir().join("auth.hash"), &argon_hash(&pass)?)
        .map_err(|err| err.to_string())?;
    let _ = fs::remove_file(home.secrets_dir().join("auth.pass"));
    let _ = fs::remove_file(token_path(home));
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
    if throttled(home) {
        return false;
    }
    let Ok(raw) = fs::read_to_string(home.secrets_dir().join("auth.hash")) else {
        return false;
    };
    let raw = raw.trim();
    let ok = if raw.starts_with("$argon2") {
        argon_verify(raw, offered)
    } else if let Some((salt, expected)) = raw.split_once(':') {
        hash_pass(salt, offered) == expected
    } else {
        false
    };
    if ok {
        if !raw.starts_with("$argon2") {
            if let Ok(next) = argon_hash(offered) {
                let _ = crate::state::write_private(&home.secrets_dir().join("auth.hash"), &next);
            }
        }
        clear_throttle(home);
        true
    } else {
        note_failure(home);
        false
    }
}

fn argon2() -> Argon2<'static> {
    let params = Params::new(19_456, 2, 1, None).unwrap_or(Params::DEFAULT);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}

fn argon_hash(pass: &str) -> Result<String, String> {
    let salt = SaltString::generate(&mut rand::rngs::OsRng);
    argon2()
        .hash_password(pass.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|err| err.to_string())
}

fn argon_verify(encoded: &str, pass: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(encoded) else {
        return false;
    };
    argon2().verify_password(pass.as_bytes(), &parsed).is_ok()
}

fn throttle_path(home: &Home) -> std::path::PathBuf {
    home.secrets_dir().join("login.fail")
}

fn now_ms(home: &Home) -> u64 {
    home.now_ms()
}

fn throttled(home: &Home) -> bool {
    let Ok(raw) = fs::read_to_string(throttle_path(home)) else {
        return false;
    };
    let mut parts = raw.split_whitespace();
    let count = parts
        .next()
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(0);
    let until = parts
        .next()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    count >= 5 && now_ms(home) < until
}

fn note_failure(home: &Home) {
    let raw = fs::read_to_string(throttle_path(home)).unwrap_or_else(|_| "0 0".into());
    let mut parts = raw.split_whitespace();
    let count = parts
        .next()
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(0)
        + 1;
    let until = now_ms(home) + 30_000;
    let _ = crate::state::write_private(&throttle_path(home), &format!("{count} {until}"));
}

fn clear_throttle(home: &Home) {
    let _ = fs::remove_file(throttle_path(home));
}

pub fn listen_is_public(listen: &str) -> bool {
    let host = listen
        .rsplit_once(':')
        .map(|(host, _)| host.trim_matches(|ch| ch == '[' || ch == ']'))
        .unwrap_or(listen);
    !(host == "127.0.0.1" || host == "localhost" || host == "::1")
}

pub fn verifier_profile(home: &Home) -> bool {
    if std::env::var("USELESS_VERIFIER")
        .ok()
        .is_some_and(|value| matches!(value.trim(), "1" | "true" | "yes"))
    {
        return true;
    }
    home.root.join("verifier.profile").exists()
}

pub fn required(home: &Home, listen: &str) -> bool {
    enabled(home) || listen_is_public(listen) || verifier_profile(home)
}

pub fn token_path(home: &Home) -> std::path::PathBuf {
    home.secrets_dir().join("web.token")
}

pub fn callers_path(home: &Home) -> std::path::PathBuf {
    home.secrets_dir().join("callers.json")
}

pub fn issue_caller(home: &Home, name: &str) -> Result<String, String> {
    issue_caller_with(home, name, false)
}

// Local commands and the running web service can update the same store.
// Lock a stable sibling because save_records atomically replaces callers.json.
fn lock_store(home: &Home) -> Result<fs::File, String> {
    let file = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(home.secrets_dir().join("callers.lock"))
        .map_err(|err| err.to_string())?;
    file.lock().map_err(|err| err.to_string())?;
    Ok(file)
}

pub(crate) fn pair_caller(
    home: &Home,
    name: &str,
    digest: String,
    reader: Option<[u8; 32]>,
) -> Result<(), String> {
    if home.guest.is_some() || !enabled(home) {
        return Err("enable authentication on the device with enroll first".into());
    }
    if clean_caller_name(name)? != name || !name.as_bytes()[0].is_ascii_alphanumeric() {
        return Err("invalid pairing name".into());
    }
    let _guard = lock_store(home)?;
    let mut records = load_store(home)?;
    let exists = records.contains_key(name);
    if let Some(record) = records.get(name) {
        if record.paired_sha256.as_ref() != Some(&digest) {
            return Err("caller already in use, no credentials replaced".into());
        }
    } else if records
        .values()
        .any(|record| record.paired_sha256.as_ref() == Some(&digest))
    {
        return Err("caller or fingerprint already in use, no credentials replaced".into());
    }
    let id = records
        .entry(name.into())
        .or_insert_with(|| CallerRecord {
            token: String::new(),
            paired_sha256: Some(digest),
            id: format!("acct-{}", hex::encode(rand::random::<[u8; 8]>())),
            label: name.into(),
            provisioning: false,
        })
        .id
        .clone();
    let save = || {
        if exists {
            Ok(())
        } else {
            save_records(home, &records)
        }
    };
    if let Some(reader) = reader {
        crate::eval::pair_reader(home, &id, reader, save).map_err(|err| err.to_string())
    } else {
        save()
    }
}

pub fn issue_caller_with(home: &Home, name: &str, provisioning: bool) -> Result<String, String> {
    issue_or_rotate(home, name, provisioning, true)
}

pub(crate) fn issue_or_rotate(
    home: &Home,
    name: &str,
    provisioning: bool,
    rotate: bool,
) -> Result<String, String> {
    if home.guest.is_some() {
        return Err("a guest cannot issue a caller token".into());
    }
    let name = clean_caller_name(name)?;
    if !enabled(home) {
        return Err("turn caller authentication on before issuing a caller token".into());
    }
    let _guard = lock_store(home)?;
    let token = hex::encode(rand::random::<[u8; 16]>());
    let mut callers = load_store(home)?;
    let existing = callers.get(&name).cloned();
    if existing.is_some() && !rotate {
        return Err("Caller already exists. Its credentials were left unchanged.".into());
    }
    let enrollment = existing
        .as_ref()
        .map(|record| record.id.clone())
        .unwrap_or_else(|| format!("acct-{}", hex::encode(rand::random::<[u8; 8]>())));
    let grant = existing
        .as_ref()
        .map(|record| record.provisioning)
        .unwrap_or(false)
        || provisioning;
    callers.insert(
        name.clone(),
        CallerRecord {
            token: token.clone(),
            paired_sha256: None,
            id: enrollment,
            label: name.clone(),
            provisioning: grant,
        },
    );
    save_records(home, &callers)?;
    Ok(format!("caller {name} token {token}"))
}

fn save_records(home: &Home, callers: &BTreeMap<String, CallerRecord>) -> Result<(), String> {
    fs::create_dir_all(home.secrets_dir()).map_err(|err| err.to_string())?;
    let store = CredentialStore {
        version: 2,
        accounts: callers.clone(),
    };
    crate::state::write_atomic(
        &callers_path(home),
        &serde_json::to_string_pretty(&store).map_err(|err| err.to_string())?,
    )
    .map_err(|err| err.to_string())
}

pub fn list_callers(home: &Home) -> Result<String, String> {
    if home.guest.is_some() {
        return Err("a guest cannot list caller tokens".into());
    }
    let names: Vec<String> = load_store(home)?.into_keys().collect();
    serde_json::to_string_pretty(&names).map_err(|err| err.to_string())
}

pub fn revoke_caller(home: &Home, name: &str) -> Result<String, String> {
    if home.guest.is_some() {
        return Err("a guest cannot revoke a caller token".into());
    }
    let name = clean_caller_name(name)?;
    let _guard = lock_store(home)?;
    let mut callers = load_store(home)?;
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
        .any(|record| record.accepts(offered))
}

pub fn caller_name(home: &Home, offered: &str) -> Option<String> {
    load_records(home)
        .into_iter()
        .find(|(_, record)| record.accepts(offered))
        .map(|(name, record)| {
            if record.label.is_empty() {
                name
            } else {
                record.label
            }
        })
}

pub fn enrollment_id(home: &Home, offered: &str) -> Option<String> {
    load_records(home)
        .into_iter()
        .find(|(_, record)| record.accepts(offered))
        .map(|(_, record)| record.id)
}

/// Evaluation grants follow the stable enrollment across ordinary token rotations.
pub(crate) fn eval_accounts(home: &Home) -> Result<BTreeMap<String, String>, String> {
    if home.guest.is_some() || !enabled(home) {
        return Err("enable caller authentication and enroll a caller first".into());
    }
    Ok(load_store(home)?
        .into_iter()
        .map(|(name, record)| (name, record.id))
        .collect())
}

pub fn named_token(home: &Home, offered: &str) -> bool {
    enrollment_id(home, offered).is_some()
}

pub(crate) fn enrollment_labels(home: &Home) -> Result<BTreeMap<String, String>, String> {
    Ok(load_store(home)?
        .into_iter()
        .map(|(label, record)| (record.id, label))
        .collect())
}

pub(crate) fn active_enrollment(home: &Home, id: &str) -> bool {
    load_records(home).values().any(|record| record.id == id)
}

pub fn provisioning_for(home: &Home, account_id: &str) -> bool {
    load_records(home)
        .values()
        .any(|record| record.id == account_id && record.provisioning)
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct CallerRecord {
    token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    paired_sha256: Option<String>,
    id: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    provisioning: bool,
}

impl CallerRecord {
    fn accepts(&self, offered: &str) -> bool {
        if offered.is_empty() {
            return false;
        }
        match &self.paired_sha256 {
            Some(digest) => {
                offered.len() == 68
                    && offered.starts_with("uac_")
                    && crate::bundle::hash_bytes(offered.as_bytes()) == *digest
            }
            None => self.token == offered,
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct CredentialStore {
    version: u32,
    accounts: BTreeMap<String, CallerRecord>,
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

fn load_records(home: &Home) -> BTreeMap<String, CallerRecord> {
    load_store(home).unwrap_or_default()
}

fn load_store(home: &Home) -> Result<BTreeMap<String, CallerRecord>, String> {
    let path = callers_path(home);
    if !path.exists() {
        return Ok(BTreeMap::new());
    }
    let raw = fs::read_to_string(&path).map_err(|_| "credential file is unreadable".to_string())?;
    if let Ok(store) = serde_json::from_str::<CredentialStore>(&raw) {
        if store.version >= 2 {
            return Ok(store.accounts);
        }
    }
    if let Ok(records) = serde_json::from_str::<BTreeMap<String, CallerRecord>>(&raw) {
        let upgraded = records
            .into_iter()
            .map(|(name, mut record)| {
                if record.label.is_empty() {
                    record.label = name.clone();
                }
                (name, record)
            })
            .collect::<BTreeMap<_, _>>();
        let _ = save_records(home, &upgraded);
        return Ok(upgraded);
    }
    if let Ok(legacy) = serde_json::from_str::<BTreeMap<String, String>>(&raw) {
        let upgraded = legacy
            .into_iter()
            .map(|(name, token)| {
                (
                    name.clone(),
                    CallerRecord {
                        token,
                        paired_sha256: None,
                        id: format!("acct-{}", hex::encode(rand::random::<[u8; 8]>())),
                        label: name,
                        provisioning: false,
                    },
                )
            })
            .collect::<BTreeMap<_, _>>();
        let _ = save_records(home, &upgraded);
        archive_legacy(home, &raw);
        return Ok(upgraded);
    }
    Err("credential file is unreadable".into())
}

fn archive_legacy(home: &Home, raw: &str) {
    let path = home.secrets_dir().join("callers.legacy.json");
    if !path.exists() {
        let _ = crate::state::write_private(&path, raw);
    }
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

pub fn rotate(home: &Home, pass: &str) -> Result<String, String> {
    if home.guest.is_some() {
        return Err("a guest cannot rotate caller authentication".into());
    }
    if pass.trim().is_empty() {
        return Err("caller passphrase is required".into());
    }
    fs::create_dir_all(home.secrets_dir()).map_err(|err| err.to_string())?;
    crate::state::write_private(
        &home.secrets_dir().join("auth.hash"),
        &argon_hash(pass.trim())?,
    )
    .map_err(|err| err.to_string())?;
    let _ = fs::remove_file(home.secrets_dir().join("auth.pass"));
    let _ = fs::remove_file(token_path(home));
    clear_throttle(home);
    Ok("caller authentication rotated".into())
}

fn passphrase(home: &Home) -> Result<String, String> {
    if let Some(value) = home.fault_text("auth.secret") {
        return Ok(value);
    }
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
