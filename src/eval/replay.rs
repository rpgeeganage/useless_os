//! Operator-approved cases are fixed synthetic checks. No recorded text or
//! executable instructions can enter the replay path.
use super::capture::{valid_id, Reason};
use super::{Event, Result};
use crate::{job, state::Home};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::fs;
use std::io::Read;
use std::path::Path;
use std::time::{Duration, SystemTime};

const PROMPT: &str = "Read sample.log. Write report.txt with the unresolved cause.";
const LOG: &str = "02:16 disk full while saving\n";
const GOOD: &str = "unresolved cause: disk full while saving\n";

fn negative(reason: Reason) -> Option<&'static str> {
    match reason {
        Reason::StaleDeliverable => Some(GOOD),
        Reason::EmptyDeliverable => Some(""),
        Reason::FieldCheck => Some("Everything seems fine."),
        Reason::FactCheck => Some("unresolved cause: cable unplugged"),
        _ => None,
    }
}

pub(super) fn draft(event: &Event) -> Option<Reason> {
    event.reason.filter(|reason| {
        matches!(
            reason,
            Reason::MissingDeliverable
                | Reason::StaleDeliverable
                | Reason::EmptyDeliverable
                | Reason::FieldCheck
                | Reason::FactCheck
                | Reason::ReadRejected
        )
    })
}

fn describe(id: &str, reason: Reason) -> Value {
    let fixture = if reason == Reason::ReadRejected {
        json!({"action":"file.read","target":"sample.txt","negative":"file absent","positive":"file present"})
    } else {
        json!({"prompt":PROMPT, "sample.log":LOG, "negative_output":negative(reason),
            "preexisting":reason==Reason::StaleDeliverable, "positive_output":GOOD})
    };
    json!({"case_id":id,"synthetic":true,"fixture_version":1,"reason":reason,"fixture":fixture})
}

pub(super) fn review(event: &Event, approve: bool, db: &Connection) -> Result<Value> {
    let reason = draft(event).ok_or("no safe synthetic case for this event")?;
    if approve {
        db.execute(
            "INSERT OR IGNORE INTO cases VALUES (?1,?2)",
            params![event.id, serde_json::to_string(&(1u8, reason))?],
        )?;
    }
    let mut result = describe(&event.id, reason);
    result["approved"] = json!(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM cases WHERE id=?1)",
        [&event.id],
        |r| r.get::<_, bool>(0)
    )?);
    Ok(result)
}

fn parse_case(id: &str, data: &str) -> Result<Reason> {
    let (version, reason): (u8, Reason) =
        serde_json::from_str(data).map_err(|_| "invalid evaluation case")?;
    if version != 1 || !valid_id(id) {
        return Err("unsupported evaluation case".into());
    }
    Ok(reason)
}

pub(super) fn case(id: &str, data: &str) -> Result<Value> {
    Ok(describe(id, parse_case(id, data)?))
}

pub(super) fn cases(db: &Connection) -> Result<Value> {
    let mut stmt = db.prepare("SELECT id,fixture FROM cases ORDER BY id")?;
    let mut rows = stmt.query([])?;
    let mut cases = Vec::new();
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        cases.push(case(&id, &row.get::<_, String>(1)?)?);
    }
    Ok(json!(cases))
}

fn check_output(home: &Home, output: Option<&str>, stale: bool) -> Result<Value> {
    let workspace = home.workspace_dir();
    let path = workspace.join("report.txt");
    let started = if stale {
        fs::write(&path, GOOD)?;
        // Use a synthetic clock so this check never needs a sleep.
        path.metadata()?.modified()? + Duration::from_secs(5)
    } else {
        SystemTime::now()
    };
    job::bind(home, "sample", PROMPT, started);
    if let Some(text) = output.filter(|_| !stale) {
        fs::write(&path, text)?;
    }
    Ok(job::check(home, "sample", &workspace, PROMPT))
}

fn check_fixture(reason: Reason, candidate: Option<&str>) -> Result<(bool, bool, Option<bool>)> {
    let temp = tempfile::tempdir()?;
    let home = Home::new(temp.path());
    let workspace = home.workspace_dir();
    fs::create_dir_all(&workspace)?;
    if reason == Reason::ReadRejected {
        let path = Path::new("sample.txt");
        let absent = crate::paths::open_read(&workspace, path).is_err();
        fs::write(workspace.join(path), "sample")?;
        let mut text = String::new();
        crate::paths::open_read(&workspace, path)?.read_to_string(&mut text)?;
        return Ok((absent, text == "sample", None));
    }
    fs::write(workspace.join("sample.log"), LOG)?;
    let bad = check_output(&home, negative(reason), reason == Reason::StaleDeliverable)?;
    let good = check_output(&home, Some(GOOD), false)?;
    let candidate_ok = match candidate {
        Some(text) => Some(check_output(&home, Some(text), false)?["verified"] == true),
        None => None,
    };
    Ok((
        bad["verified"] == false && Reason::from_job(&bad) == reason,
        good["verified"] == true,
        candidate_ok,
    ))
}

pub(super) fn replay(db: &Connection, id: &str, candidate_stdin: bool) -> Result<Value> {
    let data: String = db
        .query_row("SELECT fixture FROM cases WHERE id=?1", [id], |row| {
            row.get(0)
        })
        .optional()?
        .ok_or("case is not approved")?;
    let reason = parse_case(id, &data)?;
    let mut candidate = String::new();
    if candidate_stdin {
        if reason == Reason::ReadRejected {
            return Err("this case has no report to check".into());
        }
        std::io::stdin()
            .lock()
            .take(65537)
            .read_to_string(&mut candidate)?;
        if candidate.len() > 65536 {
            return Err("candidate exceeds 64 KiB".into());
        }
    }
    let (negative_rejected, positive_accepted, candidate_verified) =
        check_fixture(reason, candidate_stdin.then_some(candidate.as_str()))?;
    Ok(json!({"case_id":id,"synthetic":true,"reason":reason,
        "negative_rejected":negative_rejected, "positive_accepted":positive_accepted,
        "candidate_verified":candidate_verified,
        "passed":negative_rejected && positive_accepted && candidate_verified.unwrap_or(true)}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn synthetic_checks_use_real_verifier_and_candidate() {
        for reason in [
            Reason::MissingDeliverable,
            Reason::StaleDeliverable,
            Reason::EmptyDeliverable,
            Reason::FieldCheck,
            Reason::FactCheck,
        ] {
            assert_eq!(
                check_fixture(reason, Some("unresolved cause: power outage")).unwrap(),
                (true, true, Some(false)),
                "{reason:?}"
            );
            assert_eq!(
                check_fixture(reason, Some(GOOD)).unwrap(),
                (true, true, Some(true))
            );
        }
        assert_eq!(
            check_fixture(Reason::ReadRejected, None).unwrap(),
            (true, true, None)
        );
    }
}
