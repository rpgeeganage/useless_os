use super::{Event, Result};
use crate::state::Home;
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use std::fs::{self, OpenOptions};
use std::io::ErrorKind;
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub(super) const FILE: &str = "evaluation.sqlite3";

pub(super) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

pub(super) fn create_private(path: &Path) -> std::io::Result<fs::File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    options.open(path)
}

pub(super) struct Settings {
    pub enabled: bool,
    pub sample: u8,
    pub retention: u16,
    pub salt: [u8; 32],
    pub epoch: i64,
}

pub(super) fn open(home: &Home, create: bool) -> Result<Option<Connection>> {
    let path = home.root.join(FILE);
    if create {
        if !home.is_booted() {
            return Err("boot this home before enabling evaluation".into());
        }
        if let Err(error) = create_private(&path) {
            if error.kind() != ErrorKind::AlreadyExists {
                return Err(error.into());
            }
        }
    }
    let metadata = match path.symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound && !create => return Ok(None),
        other => other?,
    };
    if !metadata.is_file() {
        return Err("expected a private evaluation database file".into());
    }
    #[cfg(unix)]
    if metadata.mode() & 0o077 != 0 || metadata.nlink() != 1 {
        return Err("evaluation database must have one link and private permissions".into());
    }
    let mut db = Connection::open_with_flags(
        home.root.canonicalize()?.join(FILE),
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    db.busy_timeout(Duration::from_millis(100))?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA secure_delete=ON;")?;
    if create {
        // Exports can be long-lived readers. Allow collection to continue meanwhile.
        db.pragma_update(None, "journal_mode", "WAL")?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS settings (
                id INTEGER PRIMARY KEY CHECK(id=1), enabled INTEGER NOT NULL,
                sample INTEGER NOT NULL CHECK(sample BETWEEN 1 AND 100),
                retention INTEGER NOT NULL CHECK(retention BETWEEN 1 AND 365),
                salt BLOB NOT NULL, epoch INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS events (
                id TEXT PRIMARY KEY, utc INTEGER NOT NULL, data TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS event_time ON events(utc, id);
            CREATE TABLE IF NOT EXISTS cases (id TEXT PRIMARY KEY, fixture TEXT NOT NULL);
        ",
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO settings VALUES (1,0,100,30,?1,0)",
            [rand::random::<[u8; 32]>()],
        )?;
        tx.commit()?;
    }
    Ok(Some(db))
}

pub(super) fn settings(db: &Connection) -> Result<Settings> {
    Ok(db.query_row(
        "SELECT enabled,sample,retention,salt,epoch FROM settings WHERE id=1",
        [],
        |r| {
            Ok(Settings {
                enabled: r.get(0)?,
                sample: r.get(1)?,
                retention: r.get(2)?,
                salt: r.get(3)?,
                epoch: r.get(4)?,
            })
        },
    )?)
}

pub(super) fn prune(db: &Connection, days: u16) -> Result<()> {
    db.execute(
        "DELETE FROM events WHERE utc < ?1",
        [now() - i64::from(days) * 86400],
    )?;
    Ok(())
}

// No lock is held while a tool runs. A disable/reconfigure cancels in-flight writes.
pub(super) fn record(db: &mut Connection, epoch: i64, event: &Event) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let config = settings(&tx)?;
    if config.enabled && epoch == config.epoch {
        prune(&tx, config.retention)?;
        tx.execute(
            "INSERT INTO events VALUES (?1,?2,?3)",
            params![event.id, event.utc, serde_json::to_string(event)?],
        )?;
    }
    tx.commit()?;
    Ok(())
}

fn decode(data: &str) -> Result<Event> {
    let event: Event = serde_json::from_str(data).map_err(|_| "invalid evaluation record")?;
    event.validate()?;
    Ok(event)
}

pub(super) fn get(db: &Connection, id: &str) -> Result<Event> {
    let data: String = db
        .query_row("SELECT data FROM events WHERE id=?1", [id], |r| r.get(0))
        .optional()?
        .ok_or("unknown or expired event")?;
    let event = decode(&data)?;
    if id != event.id {
        return Err("invalid event ID".into());
    }
    Ok(event)
}

pub(super) fn visit(
    db: &Connection,
    since: i64,
    mut visitor: impl FnMut(Event) -> Result<()>,
) -> Result<()> {
    let mut stmt = db.prepare("SELECT data FROM events WHERE utc >= ?1 ORDER BY utc,id")?;
    let mut rows = stmt.query([since])?;
    while let Some(row) = rows.next()? {
        visitor(decode(&row.get::<_, String>(0)?)?)?;
    }
    Ok(())
}
