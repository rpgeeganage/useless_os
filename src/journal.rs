use crate::absence::{Kind, Sample};
use crate::state::{Home, StateError};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

static JOURNAL_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Observation {
    pub seq: u64,
    pub boot_id: String,
    pub scope: String,
    pub run_id: String,
    pub source: String,
    pub kind: String,
    pub unix: u64,
    pub coverage: String,
    pub verification_ref: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RunRead {
    pub run_id: String,
    pub observations: Vec<Observation>,
    pub next_seq: u64,
    pub coverage: String,
    pub verification_refs: Vec<String>,
}

pub fn db_path(home: &Home) -> PathBuf {
    home.mind_dir().join("observations.db")
}

pub fn boot_path(home: &Home) -> PathBuf {
    home.mind_dir().join("boot.id")
}

pub fn open(home: &Home) -> Result<Connection, StateError> {
    home.ensure_layout()?;
    let conn = Connection::open(db_path(home)).map_err(sql_err)?;
    conn.execute_batch(
        "
        PRAGMA journal_mode=WAL;
        CREATE TABLE IF NOT EXISTS observations (
            seq INTEGER PRIMARY KEY AUTOINCREMENT,
            boot_id TEXT NOT NULL,
            scope TEXT NOT NULL,
            run_id TEXT NOT NULL,
            source TEXT NOT NULL,
            kind TEXT NOT NULL,
            unix INTEGER NOT NULL,
            coverage TEXT NOT NULL,
            verification_ref TEXT
        );
        CREATE TABLE IF NOT EXISTS runs (
            run_id TEXT PRIMARY KEY,
            source TEXT NOT NULL,
            scope TEXT NOT NULL,
            label TEXT NOT NULL,
            open INTEGER NOT NULL,
            coverage TEXT NOT NULL
        );
        ",
    )
    .map_err(sql_err)?;
    Ok(conn)
}

pub fn current_boot_id(home: &Home) -> Result<String, StateError> {
    home.ensure_layout()?;
    let path = boot_path(home);
    if path.exists() {
        return Ok(fs::read_to_string(path)?.trim().to_string());
    }
    let id = hex::encode(rand::random::<[u8; 8]>());
    fs::write(&path, &id)?;
    Ok(id)
}

pub fn rotate_boot(home: &Home) -> Result<String, StateError> {
    let _guard = JOURNAL_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    home.ensure_layout()?;
    let conn = open(home)?;
    let path = boot_path(home);
    if !path.exists() {
        let id = hex::encode(rand::random::<[u8; 8]>());
        fs::write(&path, &id)?;
        return Ok(id);
    }
    let previous = fs::read_to_string(&path)?.trim().to_string();
    let next = hex::encode(rand::random::<[u8; 8]>());
    fs::write(&path, &next)?;
    if !previous.is_empty() {
        let open_runs: Vec<(String, String, String)> = {
            let mut stmt = conn
                .prepare("SELECT run_id, source, scope FROM runs WHERE open = 1")
                .map_err(sql_err)?;
            let rows = stmt
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
                .map_err(sql_err)?;
            rows.filter_map(|row| row.ok()).collect()
        };
        for (run_id, source, scope) in open_runs {
            insert_locked(&conn, &next, &scope, &run_id, &source, ("Gap", "gap", None))?;
            conn.execute(
                "UPDATE runs SET coverage = 'gap', open = 0 WHERE run_id = ?1",
                params![run_id],
            )
            .map_err(sql_err)?;
        }
    }
    Ok(next)
}

pub fn appear(home: &Home, source: &str, label: &str, scope: &str) -> Result<String, StateError> {
    let _guard = JOURNAL_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    let conn = open(home)?;
    let boot = current_boot_id(home)?;
    let ambiguous = count_open_source(&conn, source)? > 0;
    let run_id = format!("run-{}", hex::encode(rand::random::<[u8; 8]>()));
    conn.execute(
        "INSERT INTO runs(run_id, source, scope, label, open, coverage) VALUES(?1, ?2, ?3, ?4, 1, ?5)",
        params![
            run_id,
            source,
            scope,
            label,
            if ambiguous { "gap" } else { "complete" }
        ],
    )
    .map_err(sql_err)?;
    insert_locked(
        &conn,
        &boot,
        scope,
        &run_id,
        source,
        ("Attached", if ambiguous { "gap" } else { "complete" }, None),
    )?;
    if ambiguous {
        insert_locked(&conn, &boot, scope, &run_id, source, ("Gap", "gap", None))?;
    }
    drop(conn);
    crate::agentjob::feed_questions(home);
    Ok(run_id)
}

pub fn leave(home: &Home, run_id: &str) -> Result<(), StateError> {
    let _guard = JOURNAL_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    let conn = open(home)?;
    let boot = current_boot_id(home)?;
    let row: Option<(String, String, String)> = conn
        .query_row(
            "SELECT source, scope, coverage FROM runs WHERE run_id = ?1 AND open = 1",
            params![run_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(sql_err)?;
    let Some((source, scope, coverage)) = row else {
        return Ok(());
    };
    insert_locked(
        &conn,
        &boot,
        &scope,
        run_id,
        &source,
        ("Detached", &coverage, None),
    )?;
    conn.execute(
        "UPDATE runs SET open = 0 WHERE run_id = ?1",
        params![run_id],
    )
    .map_err(sql_err)?;
    drop(conn);
    crate::agentjob::feed_questions(home);
    Ok(())
}

pub fn record_gap(home: &Home, run_id: &str, reason: &str) -> Result<Observation, StateError> {
    let _guard = JOURNAL_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    let conn = open(home)?;
    let boot = current_boot_id(home)?;
    let row: (String, String) = conn
        .query_row(
            "SELECT source, scope FROM runs WHERE run_id = ?1",
            params![run_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(sql_err)?;
    let _ = reason;
    let obs = insert_locked(&conn, &boot, &row.1, run_id, &row.0, ("Gap", "gap", None))?;
    conn.execute(
        "UPDATE runs SET coverage = 'gap' WHERE run_id = ?1",
        params![run_id],
    )
    .map_err(sql_err)?;
    drop(conn);
    crate::agentjob::feed_questions(home);
    Ok(obs)
}

pub fn record_kind(
    home: &Home,
    run_id: &str,
    kind: &str,
    coverage: &str,
    verification_ref: Option<&str>,
) -> Result<Observation, StateError> {
    let _guard = JOURNAL_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    let conn = open(home)?;
    let boot = current_boot_id(home)?;
    let row: (String, String) = conn
        .query_row(
            "SELECT source, scope FROM runs WHERE run_id = ?1",
            params![run_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(sql_err)?;
    if kind == "CopyVerified" {
        return Err(StateError::Io(std::io::Error::other(
            "callers cannot assert CopyVerified",
        )));
    }
    let obs = insert_locked(
        &conn,
        &boot,
        &row.1,
        run_id,
        &row.0,
        (kind, coverage, verification_ref),
    )?;
    drop(conn);
    crate::agentjob::feed_questions(home);
    Ok(obs)
}

pub fn read_run(
    home: &Home,
    run_id: &str,
    after_seq: u64,
    limit: u64,
    scope: &str,
) -> Result<RunRead, StateError> {
    let conn = open(home)?;
    let coverage: String = conn
        .query_row(
            "SELECT coverage FROM runs WHERE run_id = ?1 AND scope = ?2",
            params![run_id, scope],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?
        .unwrap_or_else(|| "unknown".into());
    let mut stmt = conn
        .prepare(
            "SELECT seq, boot_id, scope, run_id, source, kind, unix, coverage, verification_ref
             FROM observations
             WHERE run_id = ?1 AND scope = ?2 AND seq > ?3
             ORDER BY seq ASC
             LIMIT ?4",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(
            params![run_id, scope, after_seq as i64, limit as i64],
            |row| {
                Ok(Observation {
                    seq: row.get::<_, i64>(0)? as u64,
                    boot_id: row.get(1)?,
                    scope: row.get(2)?,
                    run_id: row.get(3)?,
                    source: row.get(4)?,
                    kind: row.get(5)?,
                    unix: row.get::<_, i64>(6)? as u64,
                    coverage: row.get(7)?,
                    verification_ref: row.get(8)?,
                })
            },
        )
        .map_err(sql_err)?;
    let mut observations = Vec::new();
    for row in rows {
        observations.push(row.map_err(sql_err)?);
    }
    let next_seq = observations
        .last()
        .map(|item| item.seq)
        .unwrap_or(after_seq);
    let verification_refs = observations
        .iter()
        .filter_map(|item| item.verification_ref.clone())
        .collect();
    Ok(RunRead {
        run_id: run_id.into(),
        observations,
        next_seq,
        coverage,
        verification_refs,
    })
}

pub fn samples_for_run(home: &Home, run_id: &str, scope: &str) -> Result<Vec<Sample>, StateError> {
    let page = read_run(home, run_id, 0, 10_000, scope)?;
    let run_num = stable_run_number(run_id);
    Ok(page
        .observations
        .into_iter()
        .filter_map(|obs| {
            let kind = match obs.kind.as_str() {
                "Attached" => Kind::Attached,
                "CopyVerified" => Kind::CopyVerified,
                "Detached" => Kind::Detached,
                "Gap" => Kind::Gap,
                _ => return None,
            };
            Some(Sample {
                seq: obs.seq,
                run: run_num,
                kind,
            })
        })
        .collect())
}

pub fn verify_open_stub_copy(
    home: &Home,
    source: &std::path::Path,
    dest: &std::path::Path,
) -> Result<bool, String> {
    let run = open_run_for(home, "disk", "stub")
        .map_err(|err| err.to_string())?
        .or(open_run_for(home, "media.stub", "stub").map_err(|err| err.to_string())?);
    let Some(run_id) = run else {
        return Ok(false);
    };
    verify_regular_copy(home, &run_id, source, dest)
}

pub fn verify_regular_copy(
    home: &Home,
    run_id: &str,
    source: &std::path::Path,
    dest: &std::path::Path,
) -> Result<bool, String> {
    for path in [source, dest] {
        let meta = fs::symlink_metadata(path).map_err(|err| err.to_string())?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Ok(false);
        }
    }
    let source_bytes = fs::read(source).map_err(|err| err.to_string())?;
    let dest_bytes = fs::read(dest).map_err(|err| err.to_string())?;
    if source_bytes != dest_bytes {
        return Ok(false);
    }
    let digest = sha256_hex(&source_bytes);
    record_verified(home, run_id, &format!("verify:{digest}")).map_err(|err| err.to_string())?;
    Ok(true)
}

fn record_verified(
    home: &Home,
    run_id: &str,
    verification_ref: &str,
) -> Result<Observation, StateError> {
    let _guard = JOURNAL_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    let conn = open(home)?;
    let boot = current_boot_id(home)?;
    let row: (String, String) = conn
        .query_row(
            "SELECT source, scope FROM runs WHERE run_id = ?1",
            params![run_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(sql_err)?;
    let obs = insert_locked(
        &conn,
        &boot,
        &row.1,
        run_id,
        &row.0,
        ("CopyVerified", "complete", Some(verification_ref)),
    )?;
    drop(conn);
    crate::agentjob::feed_questions(home);
    Ok(obs)
}

pub fn note_failed_observation(home: &Home, run_id: &str) -> Result<(), StateError> {
    record_gap(home, run_id, "failed observation")?;
    Ok(())
}

pub fn latest_run(home: &Home, source: &str, label: &str) -> Result<Option<String>, StateError> {
    let conn = open(home)?;
    conn.query_row(
        "SELECT run_id FROM runs WHERE source = ?1 AND label = ?2 ORDER BY rowid DESC LIMIT 1",
        params![source, label],
        |row| row.get(0),
    )
    .optional()
    .map_err(sql_err)
}

pub fn open_run_for(home: &Home, source: &str, label: &str) -> Result<Option<String>, StateError> {
    let conn = open(home)?;
    conn.query_row(
        "SELECT run_id FROM runs WHERE source = ?1 AND label = ?2 AND open = 1 ORDER BY rowid DESC LIMIT 1",
        params![source, label],
        |row| row.get(0),
    )
    .optional()
    .map_err(sql_err)
}

pub fn sync_stub_sources(home: &Home, devices: &[crate::events::Device]) -> Result<(), StateError> {
    let _ = current_boot_id(home)?;
    let conn = open(home)?;
    let mut open_rows: Vec<(String, String, String)> = {
        let mut stmt = conn
            .prepare("SELECT run_id, source, label FROM runs WHERE open = 1")
            .map_err(sql_err)?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .map_err(sql_err)?;
        rows.filter_map(|row| row.ok()).collect()
    };
    drop(conn);
    let present: Vec<(String, String)> = devices
        .iter()
        .filter(|device| device.kind != "net")
        .map(|device| (device.kind.clone(), device.name.clone()))
        .collect();
    if crate::media::stub_dir(home).is_dir()
        && !present
            .iter()
            .any(|(kind, name)| kind == "disk" && name == "stub")
    {
        // media.stub is a simulated importer source even without a devices.stub line
    }
    let mut wanted = present;
    if crate::media::stub_dir(home).is_dir() {
        wanted.push(("disk".into(), "stub".into()));
    }
    wanted.sort();
    wanted.dedup();
    for (kind, name) in &wanted {
        if open_run_for(home, kind, name)?.is_none() {
            appear(home, kind, name, "owner")?;
        }
    }
    for (run_id, source, label) in open_rows.drain(..) {
        if !wanted
            .iter()
            .any(|(kind, name)| kind == &source && name == &label)
        {
            leave(home, &run_id)?;
        }
    }
    Ok(())
}

fn count_open_source(conn: &Connection, source: &str) -> Result<i64, StateError> {
    conn.query_row(
        "SELECT COUNT(*) FROM runs WHERE source = ?1 AND open = 1",
        params![source],
        |row| row.get(0),
    )
    .map_err(sql_err)
}

fn insert_locked(
    conn: &Connection,
    boot_id: &str,
    scope: &str,
    run_id: &str,
    source: &str,
    mark: (&str, &str, Option<&str>),
) -> Result<Observation, StateError> {
    let (kind, coverage, verification_ref) = mark;
    conn.execute(
        "INSERT INTO observations(boot_id, scope, run_id, source, kind, unix, coverage, verification_ref)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            boot_id,
            scope,
            run_id,
            source,
            kind,
            now_unix() as i64,
            coverage,
            verification_ref
        ],
    )
    .map_err(sql_err)?;
    let seq = conn.last_insert_rowid() as u64;
    Ok(Observation {
        seq,
        boot_id: boot_id.into(),
        scope: scope.into(),
        run_id: run_id.into(),
        source: source.into(),
        kind: kind.into(),
        unix: now_unix(),
        coverage: coverage.into(),
        verification_ref: verification_ref.map(|value| value.to_string()),
    })
}

fn stable_run_number(run_id: &str) -> u64 {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(run_id.as_bytes());
    u64::from_be_bytes(digest[0..8].try_into().unwrap())
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(bytes))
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
    use crate::absence::{evaluate, teach, Verdict};
    use crate::media;
    use std::thread;

    fn temp_home() -> (std::path::PathBuf, Home) {
        let root = std::env::temp_dir().join(format!(
            "useless-f06-{}-{}",
            std::process::id(),
            hex::encode(rand::random::<[u8; 4]>())
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("mind")).unwrap();
        fs::create_dir_all(root.join("workspace")).unwrap();
        fs::create_dir_all(root.join("media.stub")).unwrap();
        (root.clone(), Home::new(&root))
    }

    #[test]
    fn f06_same_label_is_not_the_same_run() {
        let (root, home) = temp_home();
        let first = appear(&home, "disk", "CAMERA", "owner").unwrap();
        leave(&home, &first).unwrap();
        let second = appear(&home, "disk", "CAMERA", "owner").unwrap();
        leave(&home, &second).unwrap();
        assert_ne!(first, second);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn f06_mismatched_bytes_are_not_verified() {
        let (root, home) = temp_home();
        fs::write(root.join("media.stub/note.txt"), "alpha").unwrap();
        let run = appear(&home, "media.stub", "stub", "owner").unwrap();
        media::copy_in(&home, Some("stub/note.txt"), Some("note.txt")).unwrap();
        fs::write(root.join("workspace/note.txt"), "changed").unwrap();
        #[cfg(unix)]
        {
            let _ = fs::remove_file(root.join("workspace/link.txt"));
            std::os::unix::fs::symlink(
                root.join("workspace/note.txt"),
                root.join("workspace/link.txt"),
            )
            .unwrap();
            assert!(!verify_regular_copy(
                &home,
                &run,
                &root.join("media.stub/note.txt"),
                &root.join("workspace/link.txt"),
            )
            .unwrap());
        }
        let verified = verify_regular_copy(
            &home,
            &run,
            &root.join("media.stub/note.txt"),
            &root.join("workspace/note.txt"),
        )
        .unwrap();
        assert!(!verified);
        let page = read_run(&home, &run, 0, 20, "owner").unwrap();
        assert!(!page
            .observations
            .iter()
            .any(|item| item.kind == "CopyVerified"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn f06_matching_copy_emits_verified() {
        let (root, home) = temp_home();
        fs::write(root.join("media.stub/note.txt"), "alpha").unwrap();
        let run = appear(&home, "media.stub", "stub", "owner").unwrap();
        media::copy_in(&home, Some("stub/note.txt"), Some("note.txt")).unwrap();
        let verified = verify_regular_copy(
            &home,
            &run,
            &root.join("media.stub/note.txt"),
            &root.join("workspace/note.txt"),
        )
        .unwrap();
        assert!(verified);
        assert!(record_kind(&home, &run, "CopyVerified", "complete", Some("caller")).is_err());
        leave(&home, &run).unwrap();
        let samples = samples_for_run(&home, &run, "owner").unwrap();
        assert!(samples.iter().any(|item| item.kind == Kind::CopyVerified));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn f06_restart_during_run_is_unknown() {
        let (root, home) = temp_home();
        let run = appear(&home, "media.stub", "stub", "owner").unwrap();
        rotate_boot(&home).unwrap();
        let samples = samples_for_run(&home, &run, "owner").unwrap();
        let good = vec![
            Sample {
                seq: 1,
                run: 7,
                kind: Kind::Attached,
            },
            Sample {
                seq: 2,
                run: 7,
                kind: Kind::CopyVerified,
            },
            Sample {
                seq: 3,
                run: 7,
                kind: Kind::Detached,
            },
        ];
        let rule = teach(&good, 2).unwrap();
        let run_num = samples[0].run;
        assert_eq!(evaluate(&rule, run_num, &samples), Verdict::Unknown);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn f06_concurrent_inserts_have_distinct_sequences() {
        let (root, home) = temp_home();
        let run = appear(&home, "media.stub", "stub", "owner").unwrap();
        let home_a = home.clone();
        let home_b = home.clone();
        let run_a = run.clone();
        let run_b = run.clone();
        let left = thread::spawn(move || {
            record_kind(&home_a, &run_a, "Note", "complete", Some("a")).unwrap()
        });
        let right = thread::spawn(move || {
            record_kind(&home_b, &run_b, "Note", "complete", Some("b")).unwrap()
        });
        let one = left.join().unwrap();
        let two = right.join().unwrap();
        assert_ne!(one.seq, two.seq);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn f06_pages_match_a_single_read() {
        let (root, home) = temp_home();
        fs::write(root.join("media.stub/note.txt"), "alpha").unwrap();
        let run = appear(&home, "media.stub", "stub", "owner").unwrap();
        media::copy_in(&home, Some("stub/note.txt"), Some("note.txt")).unwrap();
        verify_regular_copy(
            &home,
            &run,
            &root.join("media.stub/note.txt"),
            &root.join("workspace/note.txt"),
        )
        .unwrap();
        leave(&home, &run).unwrap();
        let all = read_run(&home, &run, 0, 50, "owner").unwrap();
        let mut paged = Vec::new();
        let mut after = 0;
        loop {
            let page = read_run(&home, &run, after, 2, "owner").unwrap();
            if page.observations.is_empty() {
                break;
            }
            after = page.next_seq;
            paged.extend(page.observations);
        }
        assert_eq!(all.observations, paged);
        let seqs: Vec<u64> = paged.iter().map(|item| item.seq).collect();
        let mut unique = seqs.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(seqs.len(), unique.len());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn f06_legacy_event_readers_still_work() {
        let (root, home) = temp_home();
        fs::write(crate::events::stub_path(&home), "").unwrap();
        crate::events::record_baseline(&home).unwrap();
        fs::write(crate::events::stub_path(&home), "usb Flipper Zero\n").unwrap();
        let events = crate::events::scan_and_record(&home).unwrap();
        assert_eq!(events.len(), 1);
        let listed = crate::events::list_events(&home).unwrap();
        assert!(listed.contains("Flipper Zero"));
        let loaded = crate::events::load_events(&home).unwrap();
        assert_eq!(loaded[0].seq, 1);
        assert_eq!(loaded[0].kind, "usb");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn f06_gap_evaluates_unknown() {
        let (root, home) = temp_home();
        let run = appear(&home, "media.stub", "stub", "owner").unwrap();
        record_gap(&home, &run, "missed coverage").unwrap();
        leave(&home, &run).unwrap();
        let samples = samples_for_run(&home, &run, "owner").unwrap();
        let good = vec![
            Sample {
                seq: 1,
                run: 7,
                kind: Kind::Attached,
            },
            Sample {
                seq: 2,
                run: 7,
                kind: Kind::CopyVerified,
            },
            Sample {
                seq: 3,
                run: 7,
                kind: Kind::Detached,
            },
        ];
        let rule = teach(&good, 2).unwrap();
        assert_eq!(evaluate(&rule, samples[0].run, &samples), Verdict::Unknown);
        let _ = fs::remove_dir_all(&root);
    }
}
