use crate::state::{Home, StateError};
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_FACTS: usize = 200;
const MAX_KEY: usize = 64;
const MAX_VALUE: usize = 2000;
const MAX_GAPS: usize = 100;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Fact {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Gap {
    pub wanted: String,
    pub tried: String,
    pub unix: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Watch {
    #[serde(default)]
    pub guest: String,
}

pub fn world_path(home: &Home) -> PathBuf {
    match &home.guest {
        Some(name) => home.agent_dir(name).join("world.json"),
        None => home.mind_dir().join("world.json"),
    }
}

pub fn gaps_path(home: &Home) -> PathBuf {
    home.mind_dir().join("gaps.json")
}

pub fn watch_path(home: &Home) -> PathBuf {
    home.mind_dir().join("watch.json")
}

pub fn watch_log_path(home: &Home) -> PathBuf {
    home.mind_dir().join("watch.jsonl")
}

pub fn load_facts(home: &Home) -> Result<Vec<Fact>, StateError> {
    if let Ok(facts) = crate::store::world_facts(home) {
        if !facts.is_empty() {
            return Ok(facts);
        }
    }
    read_json_vec(&world_path(home))
}

pub fn save_facts(home: &Home, facts: &[Fact]) -> Result<(), StateError> {
    write_json(&world_path(home), facts)
}

pub fn read(home: &Home, target: Option<&str>) -> Result<String, String> {
    let facts = load_facts(home).map_err(|err| err.to_string())?;
    match target.map(str::trim).filter(|value| !value.is_empty()) {
        Some(key) => {
            let fact = facts
                .iter()
                .find(|fact| fact.key == key)
                .ok_or_else(|| format!("no world fact named {key}"))?;
            Ok(serde_json::to_string_pretty(fact).map_err(|err| err.to_string())?)
        }
        None => serde_json::to_string_pretty(&facts).map_err(|err| err.to_string()),
    }
}

pub fn write(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    let key = clean_key(target)?;
    let value = text.unwrap_or("").trim();
    if value.is_empty() {
        return Err("world fact text is required".into());
    }
    if value.len() > MAX_VALUE {
        return Err("world fact is too long".into());
    }
    let mut facts = load_facts(home).map_err(|err| err.to_string())?;
    if let Some(existing) = facts.iter_mut().find(|fact| fact.key == key) {
        existing.value = value.into();
    } else {
        if facts.len() >= MAX_FACTS {
            return Err("the world already holds 200 facts".into());
        }
        facts.push(Fact {
            key: key.clone(),
            value: value.into(),
        });
    }
    facts.sort_by(|left, right| left.key.cmp(&right.key));
    save_facts(home, &facts).map_err(|err| err.to_string())?;
    let _ = crate::store::put_world_fact(home, &key, value);
    Ok(format!("remembered {key}"))
}

pub fn find(home: &Home, target: Option<&str>) -> Result<String, String> {
    let needle = target.unwrap_or("").trim().to_ascii_lowercase();
    if needle.is_empty() {
        return Err("search text is required".into());
    }
    let facts: Vec<Fact> = load_facts(home)
        .map_err(|err| err.to_string())?
        .into_iter()
        .filter(|fact| {
            fact.key.to_ascii_lowercase().contains(&needle)
                || fact.value.to_ascii_lowercase().contains(&needle)
        })
        .collect();
    serde_json::to_string_pretty(&facts).map_err(|err| err.to_string())
}

pub fn forget(home: &Home, target: Option<&str>) -> Result<String, String> {
    let key = clean_key(target)?;
    let mut facts = load_facts(home).map_err(|err| err.to_string())?;
    let before = facts.len();
    facts.retain(|fact| fact.key != key);
    if facts.len() == before {
        return Err(format!("no world fact named {key}"));
    }
    save_facts(home, &facts).map_err(|err| err.to_string())?;
    let _ = crate::store::delete_world_fact(home, &key);
    Ok(format!("forgot {key}"))
}

pub fn record_gap(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    if home.guest.is_some() {
        return Err("a guest cannot record a device gap".into());
    }
    let wanted = target.unwrap_or("").trim();
    if wanted.is_empty() {
        return Err("the missing job is required".into());
    }
    if wanted.len() > 200 {
        return Err("the missing job name is too long".into());
    }
    let tried = text.unwrap_or("").trim();
    let mut gaps = load_gaps(home).map_err(|err| err.to_string())?;
    gaps.push(Gap {
        wanted: wanted.into(),
        tried: tried.into(),
        unix: now_unix(),
    });
    if gaps.len() > MAX_GAPS {
        gaps.drain(0..gaps.len() - MAX_GAPS);
    }
    write_json(&gaps_path(home), &gaps).map_err(|err| err.to_string())?;
    if let Ok(spec) = serde_json::from_str::<serde_json::Value>(tried) {
        let missing = spec
            .get("missing")
            .and_then(|value| value.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(|value| value.to_string()))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let denied = spec
            .get("denied")
            .and_then(|value| value.as_bool())
            .unwrap_or(false);
        crate::agentjob::remember_structured_gap(home, wanted, missing, denied);
    }
    Ok(format!("recorded missing job {wanted}"))
}

pub fn load_gaps(home: &Home) -> Result<Vec<Gap>, StateError> {
    read_json_vec(&gaps_path(home))
}

pub fn backup(home: &Home) -> Result<String, String> {
    if home.guest.is_some() {
        return Err("a guest cannot back up the device workspace".into());
    }
    let workspace = home.owner_workspace_dir();
    let stamp = now_unix();
    let name = format!("backups/backup-{stamp}.tar.gz");
    let archive = workspace.join(&name);
    if let Some(parent) = archive.parent() {
        fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    if archive.exists() {
        return Err("backup archive already exists".into());
    }
    let output = Command::new("tar")
        .args(["-czf"])
        .arg(&archive)
        .arg("--exclude=backups")
        .arg("-C")
        .arg(&workspace)
        .arg(".")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|err| err.to_string())?;
    if !output.status.success() {
        let _ = fs::remove_file(&archive);
        return Err(format!(
            "backup failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(format!("backed up workspace to {name}"))
}

pub fn set_watch(home: &Home, target: Option<&str>) -> Result<String, String> {
    if home.guest.is_some() {
        return Err("a guest cannot assign the device watcher".into());
    }
    let name = target.unwrap_or("").trim();
    if name.is_empty() {
        write_json(&watch_path(home), &Watch::default()).map_err(|err| err.to_string())?;
        return Ok("cleared the watch guest".into());
    }
    let guests = home.load_guests().map_err(|err| err.to_string())?;
    if !guests.iter().any(|guest| guest.name == name) {
        return Err(format!("no guest named {name}"));
    }
    write_json(&watch_path(home), &Watch { guest: name.into() }).map_err(|err| err.to_string())?;
    Ok(format!("watching with {name}"))
}

pub fn read_watch(home: &Home) -> Result<String, String> {
    if home.guest.is_some() {
        return Err("a guest cannot read the device watch".into());
    }
    let watch = load_watch(home).map_err(|err| err.to_string())?;
    let log = load_watch_log(home).map_err(|err| err.to_string())?;
    serde_json::to_string_pretty(&serde_json::json!({
        "guest": watch.guest,
        "notices": log,
    }))
    .map_err(|err| err.to_string())
}

pub fn load_watch(home: &Home) -> Result<Watch, StateError> {
    let path = watch_path(home);
    if !path.exists() {
        return Ok(Watch::default());
    }
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

pub fn note_watch(home: &Home, notice: &str) -> Result<(), StateError> {
    let watch = load_watch(home)?;
    if watch.guest.trim().is_empty() {
        return Ok(());
    }
    home.ensure_layout()?;
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(watch_log_path(home))?;
    let line = serde_json::json!({
        "unix": now_unix(),
        "guest": watch.guest,
        "notice": notice,
    });
    writeln!(file, "{line}")?;
    Ok(())
}

fn load_watch_log(home: &Home) -> Result<Vec<serde_json::Value>, StateError> {
    let path = watch_log_path(home);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let file = fs::File::open(path)?;
    let mut rows = Vec::new();
    for line in BufReader::new(file).lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        rows.push(serde_json::from_str(&line)?);
    }
    if rows.len() > 50 {
        rows = rows.split_off(rows.len() - 50);
    }
    Ok(rows)
}

fn clean_key(target: Option<&str>) -> Result<String, String> {
    let key = target.unwrap_or("").trim();
    if key.is_empty() || key.len() > MAX_KEY {
        return Err("world fact name is required".into());
    }
    if !key
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | ':'))
    {
        return Err("world fact name is invalid".into());
    }
    Ok(key.to_string())
}

fn read_json_vec<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<Vec<T>, StateError> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

fn write_json<T: Serialize + ?Sized>(path: &Path, value: &T) -> Result<(), StateError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, serde_json::to_vec_pretty(value)?)?;
    Ok(())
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
    fn remembers_and_forgets_a_fact() {
        let root = std::env::temp_dir().join(format!("useless-world-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("mind")).unwrap();
        let home = Home::new(&root);
        write(&home, Some("place:desk"), Some("the small lamp")).unwrap();
        let found = find(&home, Some("lamp")).unwrap();
        assert!(found.contains("place:desk"), "{found}");
        forget(&home, Some("place:desk")).unwrap();
        assert!(read(&home, Some("place:desk")).is_err());
        let _ = fs::remove_dir_all(&root);
    }
}
