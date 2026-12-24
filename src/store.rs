use crate::state::{Home, StateError};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Memory {
    pub key: String,
    pub value: String,
    pub kind: String,
    pub unix: u64,
}

pub fn db_path(home: &Home) -> PathBuf {
    match &home.guest {
        Some(name) => home.agent_dir(name).join("agent.db"),
        None => home.mind_dir().join("agent.db"),
    }
}

pub fn open_path(path: &std::path::Path) -> Result<Connection, StateError> {
    Connection::open(path).map_err(sql_err)
}

pub fn open(home: &Home) -> Result<Connection, StateError> {
    home.ensure_layout()?;
    if let Some(name) = &home.guest {
        fs::create_dir_all(home.agent_dir(name))?;
    }
    let path = db_path(home);
    if crate::crypt::locked(home) {
        return Err(StateError::Io(std::io::Error::other(
            "vault is locked. Unlock it before memory work.",
        )));
    }
    let conn = Connection::open(path).map_err(sql_err)?;
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS memories (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL,
            kind TEXT NOT NULL,
            unix INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS calendar (
            id TEXT PRIMARY KEY,
            due_unix INTEGER NOT NULL,
            title TEXT NOT NULL,
            fired INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS mail (
            id TEXT PRIMARY KEY,
            sender TEXT NOT NULL,
            recipient TEXT NOT NULL,
            subject TEXT NOT NULL,
            body TEXT NOT NULL,
            unix INTEGER NOT NULL,
            seen INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS peers (
            name TEXT PRIMARY KEY,
            addr TEXT NOT NULL
        );
        ",
    )
    .map_err(sql_err)?;
    migrate_world(home, &conn)?;
    Ok(conn)
}

pub fn write_memory(home: &Home, key: &str, value: &str, kind: &str) -> Result<String, String> {
    let key = clean_key(key)?;
    if value.trim().is_empty() {
        return Err("memory text is required".into());
    }
    if value.len() > 4000 {
        return Err("memory is too long".into());
    }
    let conn = open(home).map_err(|err| err.to_string())?;
    conn.execute(
        "INSERT INTO memories(key, value, kind, unix) VALUES(?1, ?2, ?3, ?4)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value, kind=excluded.kind, unix=excluded.unix",
        params![key, value.trim(), kind, now_unix() as i64],
    )
    .map_err(|err| err.to_string())?;
    Ok(format!("remembered {key}"))
}

pub fn read_memory(home: &Home, target: Option<&str>) -> Result<String, String> {
    let conn = open(home).map_err(|err| err.to_string())?;
    match target.map(str::trim).filter(|value| !value.is_empty()) {
        Some(key) => {
            let memory = load_one(&conn, key)?;
            serde_json::to_string_pretty(&memory).map_err(|err| err.to_string())
        }
        None => {
            let memories = load_all(&conn)?;
            serde_json::to_string_pretty(&memories).map_err(|err| err.to_string())
        }
    }
}

pub fn find_memory(home: &Home, target: Option<&str>) -> Result<String, String> {
    let needle = target.unwrap_or("").trim().to_ascii_lowercase();
    if needle.is_empty() {
        return Err("search text is required".into());
    }
    let conn = open(home).map_err(|err| err.to_string())?;
    let found: Vec<Memory> = load_all(&conn)?
        .into_iter()
        .filter(|item| {
            item.key.to_ascii_lowercase().contains(&needle)
                || item.value.to_ascii_lowercase().contains(&needle)
        })
        .collect();
    serde_json::to_string_pretty(&found).map_err(|err| err.to_string())
}

pub fn forget_memory(home: &Home, target: Option<&str>) -> Result<String, String> {
    let key = clean_key(target.unwrap_or(""))?;
    let conn = open(home).map_err(|err| err.to_string())?;
    let changed = conn
        .execute("DELETE FROM memories WHERE key = ?1", params![key])
        .map_err(|err| err.to_string())?;
    if changed == 0 {
        return Err(format!("no memory named {key}"));
    }
    Ok(format!("forgot {key}"))
}

pub fn world_facts(home: &Home) -> Result<Vec<crate::world::Fact>, String> {
    let conn = open(home).map_err(|err| err.to_string())?;
    let mut stmt = conn
        .prepare("SELECT key, value FROM memories WHERE kind = 'world' ORDER BY key")
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(crate::world::Fact {
                key: row.get(0)?,
                value: row.get(1)?,
            })
        })
        .map_err(|err| err.to_string())?;
    let mut facts = Vec::new();
    for row in rows {
        facts.push(row.map_err(|err| err.to_string())?);
    }
    Ok(facts)
}

pub fn put_world_fact(home: &Home, key: &str, value: &str) -> Result<(), String> {
    let conn = open(home).map_err(|err| err.to_string())?;
    conn.execute(
        "INSERT INTO memories(key, value, kind, unix) VALUES(?1, ?2, 'world', ?3)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value, kind='world', unix=excluded.unix",
        params![key, value, now_unix() as i64],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

pub fn delete_world_fact(home: &Home, key: &str) -> Result<(), String> {
    let conn = open(home).map_err(|err| err.to_string())?;
    conn.execute(
        "DELETE FROM memories WHERE key = ?1 AND kind = 'world'",
        params![key],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

pub fn count_memories(home: &Home) -> usize {
    open(home)
        .ok()
        .and_then(|conn| {
            conn.query_row("SELECT COUNT(*) FROM memories", [], |row| {
                row.get::<_, i64>(0)
            })
            .ok()
        })
        .unwrap_or(0) as usize
}

fn migrate_world(home: &Home, conn: &Connection) -> Result<(), StateError> {
    let path = crate::world::world_path(home);
    if !path.exists() {
        return Ok(());
    }
    let facts: Vec<crate::world::Fact> =
        serde_json::from_slice(&fs::read(path)?).unwrap_or_default();
    for fact in facts {
        let _ = conn.execute(
            "INSERT OR IGNORE INTO memories(key, value, kind, unix) VALUES(?1, ?2, 'world', ?3)",
            params![fact.key, fact.value, now_unix() as i64],
        );
    }
    Ok(())
}

fn load_all(conn: &Connection) -> Result<Vec<Memory>, String> {
    let mut stmt = conn
        .prepare("SELECT key, value, kind, unix FROM memories ORDER BY key")
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(Memory {
                key: row.get(0)?,
                value: row.get(1)?,
                kind: row.get(2)?,
                unix: row.get::<_, i64>(3)? as u64,
            })
        })
        .map_err(|err| err.to_string())?;
    let mut memories = Vec::new();
    for row in rows {
        memories.push(row.map_err(|err| err.to_string())?);
    }
    Ok(memories)
}

fn load_one(conn: &Connection, key: &str) -> Result<Memory, String> {
    conn.query_row(
        "SELECT key, value, kind, unix FROM memories WHERE key = ?1",
        params![key],
        |row| {
            Ok(Memory {
                key: row.get(0)?,
                value: row.get(1)?,
                kind: row.get(2)?,
                unix: row.get::<_, i64>(3)? as u64,
            })
        },
    )
    .map_err(|_| format!("no memory named {key}"))
}

fn clean_key(key: &str) -> Result<String, String> {
    let key = key.trim();
    if key.is_empty() || key.len() > 64 {
        return Err("memory name is required".into());
    }
    if !key
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | ':'))
    {
        return Err("memory name is invalid".into());
    }
    Ok(key.to_string())
}

fn sql_err(err: rusqlite::Error) -> StateError {
    StateError::Io(std::io::Error::other(err.to_string()))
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
    fn stores_and_finds_sqlite_memory() {
        let root = std::env::temp_dir().join(format!("useless-store-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("mind")).unwrap();
        let home = Home::new(&root);
        write_memory(&home, "person:ada", "likes tea", "note").unwrap();
        let found = find_memory(&home, Some("tea")).unwrap();
        assert!(found.contains("person:ada"), "{found}");
        forget_memory(&home, Some("person:ada")).unwrap();
        let _ = fs::remove_dir_all(&root);
    }
}
