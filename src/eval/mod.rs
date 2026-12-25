//! Local evaluation with explicitly delegated, read-only access to evidence.
mod access;
mod capture;
mod feed;
pub(crate) mod remote;
#[cfg(test)]
mod remote_tests;
mod replay;
mod report;
mod store;

use crate::state::Home;
pub use access::Scope;
use capture::Event;
pub(crate) use capture::Observation;
pub use capture::Recovery;
use rusqlite::{params, Connection, TransactionBehavior};
use serde_json::{json, Value};
use std::io::{self, BufWriter, Write};
use std::path::PathBuf;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Reserve a self-only reader before publishing a new enrollment. Repeating an
/// approval after an interrupted commit preserves the enrollment and cursor key.
pub(crate) fn pair_reader(
    home: &Home,
    id: &str,
    digest: [u8; 32],
    save_caller: impl FnOnce() -> std::result::Result<(), String>,
) -> Result<()> {
    let disabled = "operator must opt in with eval enable before pairing a reader";
    let mut db = store::open(home, false)?.ok_or(disabled)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let config = store::settings(&tx)?;
    if !config.enabled {
        return Err(disabled.into());
    }
    let owner = capture::tag(&config.salt, "owner", id);
    tx.execute(
        "INSERT OR IGNORE INTO readers(owner,digest,cursor_key,all_events,can_export,can_cases)
         VALUES(?1,?2,?3,0,1,0)",
        params![owner, digest, rand::random::<[u8; 32]>()],
    )?;
    if !tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM readers WHERE owner=?1 AND digest=?2
         AND all_events=0 AND can_export=1 AND can_cases=0)",
        params![owner, digest],
        |r| r.get::<_, bool>(0),
    )? {
        return Err("evaluation grant conflict, no credentials replaced".into());
    }
    save_caller()?;
    tx.commit()?;
    Ok(())
}

#[derive(clap::Subcommand)]
pub enum Command {
    /// Start or reconfigure local collection for this booted home.
    Enable {
        #[arg(long, value_parser=clap::value_parser!(u8).range(1..=100))]
        sample_percent: Option<u8>,
        #[arg(long, value_parser=clap::value_parser!(u16).range(1..=365))]
        retention_days: Option<u16>,
    },
    /// Stop collecting while retaining existing records under their expiry policy.
    Disable,
    /// Show sampling, retention and record counts.
    Status,
    /// Issue or rotate a separate, read-only evaluator token for an enrollment.
    Grant {
        caller: String,
        #[arg(long, value_enum, default_value = "self")]
        scope: Scope,
        /// Permit event pages and JSONL exports.
        #[arg(long)]
        export: bool,
        /// Permit approved synthetic case pages.
        #[arg(long)]
        cases: bool,
    },
    /// List active evaluation grants without revealing tokens.
    Grants,
    /// Revoke evaluation access without removing the ordinary caller.
    Revoke { caller: String },
    /// Summarize terminal outcomes, verification and latency.
    Report {
        /// Look back from now, e.g. 30m, 24h or 7d. Defaults to all retained events.
        #[arg(long, value_parser=window)]
        since: Option<i64>,
    },
    /// List events needing review, including completed tasks that failed verification.
    Failures {
        #[arg(long, value_parser=window)]
        since: Option<i64>,
    },
    /// Write sanitized event records to stdout or a new private file.
    Export {
        #[arg(long,default_value="jsonl",value_parser=["jsonl"])]
        format: String,
        #[arg(long, value_parser=window)]
        since: Option<i64>,
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Add operator labels. Omitted fields stay unchanged.
    Mark {
        event_id: String,
        #[arg(long, value_parser=yes_no)]
        intervention: Option<bool>,
        #[arg(long, value_parser=yes_no)]
        correction: Option<bool>,
        #[arg(long, value_enum)]
        recovery: Option<Recovery>,
    },
    /// Preview a synthetic regression case for a supported failure.
    Review { event_id: String },
    /// Keep a synthetic case after the event expires.
    Approve { event_id: String },
    /// List permanent, approved cases.
    Cases,
    /// Check a synthetic fixture without invoking the agent or provider.
    Replay {
        case_id: String,
        /// Also grade a candidate UTF-8 report from stdin (64 KiB maximum).
        #[arg(long)]
        candidate_stdin: bool,
    },
}

fn yes_no(text: &str) -> std::result::Result<bool, String> {
    match text {
        "yes" => Ok(true),
        "no" => Ok(false),
        _ => Err("use yes or no".into()),
    }
}

fn window(text: &str) -> std::result::Result<i64, String> {
    let units = [('s', 1), ('m', 60), ('h', 3600), ('d', 86400)];
    units
        .into_iter()
        .find_map(|(unit, factor)| {
            let number = text.strip_suffix(unit)?;
            if !number.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            number
                .parse::<i64>()
                .ok()?
                .checked_mul(factor)
                .filter(|&n| n > 0)
        })
        .ok_or_else(|| "use a positive window such as 30m, 24h or 7d".into())
}

fn cutoff(since: Option<i64>) -> i64 {
    since.map_or(0, |seconds| (store::now() - seconds).max(0))
}

/// Operator display only. Never create an evaluation store by opening the console.
pub(crate) fn collection_enabled(home: &Home) -> Result<bool> {
    match store::reader(home)? {
        Some(db) => Ok(store::settings(&db)?.enabled),
        None => Ok(false),
    }
}

fn status(db: &Connection) -> Result<Value> {
    let config = store::settings(db)?;
    let events: i64 = db.query_row("SELECT count(*) FROM events", [], |row| row.get(0))?;
    let cases: i64 = db.query_row("SELECT count(*) FROM cases", [], |row| row.get(0))?;
    Ok(
        json!({"enabled":config.enabled,"events":events,"approved_cases":cases,
        "sample_percent":config.sample,"retention_days":config.retention}),
    )
}

fn print_json(value: &Value) -> Result<()> {
    let mut output = io::stdout().lock();
    serde_json::to_writer_pretty(&mut output, value)?;
    writeln!(output)?;
    Ok(())
}

pub fn run(home: &Home, command: Command) -> Result<()> {
    use Command::*;
    if home.guest.is_some() {
        return Err("evaluation is operator only".into());
    }
    let Some(mut db) = store::open(home, matches!(command, Enable { .. }))? else {
        if matches!(command, Status | Disable) {
            return print_json(&json!({"enabled":false,"events":0,"approved_cases":0,
                "sample_percent":null,"retention_days":null}));
        }
        return Err("no evaluations in this home, run eval enable first".into());
    };
    // Expire old rows under the old policy, including before extending retention.
    store::prune(&db, store::settings(&db)?.retention)?;
    let value = match command {
        Enable {
            sample_percent,
            retention_days,
        } => {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute(
                "UPDATE settings SET enabled=1,sample=coalesce(?1,sample),
                retention=coalesce(?2,retention),epoch=epoch+1",
                params![sample_percent, retention_days],
            )?;
            store::prune(&tx, store::settings(&tx)?.retention)?;
            tx.commit()?;
            status(&db)?
        }
        Disable => {
            db.execute("UPDATE settings SET enabled=0,epoch=epoch+1", [])?;
            status(&db)?
        }
        Status => status(&db)?,
        Grant {
            caller,
            scope,
            export,
            cases,
        } => access::grant(home, &db, &caller, scope, export, cases)?,
        Grants => access::list(home, &db)?,
        Revoke { caller } => access::revoke(home, &db, &caller)?,
        Report { since } => report::report(&db, cutoff(since))?,
        Failures { since } => report::failures(&db, cutoff(since))?,
        Export { since, output, .. } => {
            let from = cutoff(since);
            return match output {
                Some(path) => {
                    report::export(&db, from, BufWriter::new(store::create_private(&path)?))
                }
                None => report::export(&db, from, io::stdout().lock()),
            };
        }
        Mark {
            event_id,
            intervention,
            correction,
            recovery,
        } => {
            if intervention.is_none() && correction.is_none() && recovery.is_none() {
                return Err("supply --intervention, --correction or --recovery".into());
            }
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let mut event = store::get(&tx, &event_id)?;
            if event.kind == capture::Kind::Boot && recovery.is_some() {
                return Err("boot recovery is recorded by the runtime".into());
            }
            event.intervention = intervention.or(event.intervention);
            event.correction = correction.or(event.correction);
            event.recovery = recovery.or(event.recovery);
            tx.execute(
                "UPDATE events SET data=?1 WHERE id=?2",
                params![serde_json::to_string(&event)?, event_id],
            )?;
            tx.commit()?;
            json!(event)
        }
        Review { event_id } => replay::review(&store::get(&db, &event_id)?, false, &db)?,
        Approve { event_id } => replay::review(&store::get(&db, &event_id)?, true, &db)?,
        Cases => replay::cases(&db)?,
        Replay {
            case_id,
            candidate_stdin,
        } => replay::replay(&db, &case_id, candidate_stdin)?,
    };
    print_json(&value)?;
    if value["passed"] == false {
        return Err("regression check failed".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Runtime;

    fn collector() -> (tempfile::TempDir, Runtime, Connection) {
        let root = tempfile::tempdir().unwrap();
        let runtime = Runtime::new(root.path(), root.path().join("inputs"));
        runtime.home.mark_booted().unwrap();
        let db = store::open(&runtime.home, true).unwrap().unwrap();
        db.execute("UPDATE settings SET enabled=1", []).unwrap();
        (root, runtime, db)
    }

    #[test]
    fn completion_verification_and_delivery_are_independent() {
        let (_root, runtime, db) = collector();
        for (index, job) in [
            json!({"expected":null,"delivered":false,"verified":false}),
            json!({"expected":"private.txt","delivered":true,"verified":false,
                "reason":"fact check failed","readback":"confidential"}),
            json!({"expected":"private.txt","delivered":true,"verified":true}),
        ]
        .into_iter()
        .enumerate()
        {
            Observation::task(&runtime, &format!("task-{index}"))
                .unwrap()
                .finish_task(&job, Some(true));
        }
        let stats = report::report(&db, 0).unwrap();
        let tasks = &stats["by_kind"]["task"];
        assert_eq!(tasks["outcomes"]["completed"], 3);
        assert_eq!(tasks["verified"], 1);
        assert_eq!(tasks["verification_failed"], 1);
        assert_eq!(tasks["completed_without_passing_check"], 1);
        assert_eq!(tasks["unmeasured"], 1);
        let failures = report::failures(&db, 0).unwrap();
        assert_eq!(failures.as_array().unwrap().len(), 1);
        assert_eq!(failures[0]["reason"], "fact_check");
        let mut bytes = Vec::new();
        report::export(&db, 0, &mut bytes).unwrap();
        let export = String::from_utf8(bytes).unwrap();
        for sensitive in ["private.txt", "confidential", "task-0", "task-1", "task-2"] {
            assert!(!export.contains(sensitive));
        }
    }

    #[test]
    fn stable_sampling_and_disabling_while_a_task_is_running() {
        let (_root, runtime, db) = collector();
        let pending = Observation::task(&runtime, "in-flight").unwrap();
        db.execute("UPDATE settings SET enabled=0,epoch=epoch+1", [])
            .unwrap();
        assert!(Observation::task(&runtime, "new").is_none());
        db.execute(
            "UPDATE settings SET enabled=1,epoch=epoch+1,sample=50,salt=zeroblob(32)",
            [],
        )
        .unwrap();
        pending.finish_task(&Value::Null, Some(true));
        assert_eq!(status(&db).unwrap()["events"], 0);
        let mut selected = 0;
        for index in 0..24 {
            let key = format!("sample-{index}");
            let included = Observation::task(&runtime, &key).is_some();
            assert_eq!(included, Observation::task(&runtime, &key).is_some());
            selected += usize::from(included);
        }
        assert!(selected > 0 && selected < 24);
    }

    #[test]
    fn lookback_rejects_invalid_and_overflowing_windows() {
        assert_eq!(window("7d").unwrap(), 604800);
        assert_eq!(window("30m").unwrap(), 1800);
        for bad in ["0d", "-1h", "1", "d", "30m1h", "9223372036854775807d", "🦀"] {
            assert!(window(bad).is_err());
        }
    }
}
