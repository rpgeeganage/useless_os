use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Statement {
    pub statement_id: String,
    pub batch: String,
    pub original: String,
    pub original_status: String,
    pub original_time: u64,
    pub subscriber: String,
    pub revisions: Vec<Amendment>,
    pub cancelled: bool,
    pub expired: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Amendment {
    pub revision: u64,
    pub evidence_id: String,
    pub text: String,
    pub late: bool,
}

pub fn path(root: &Path, statement_id: &str) -> PathBuf {
    root.join(format!("{statement_id}.json"))
}

pub fn save(root: &Path, statement: &Statement) -> Result<(), String> {
    fs::create_dir_all(root).map_err(|err| err.to_string())?;
    fs::write(
        path(root, &statement.statement_id),
        serde_json::to_vec_pretty(statement).unwrap(),
    )
    .map_err(|err| err.to_string())
}

pub fn load(root: &Path, statement_id: &str) -> Result<Statement, String> {
    let raw = fs::read_to_string(path(root, statement_id)).map_err(|err| err.to_string())?;
    serde_json::from_str(&raw).map_err(|err| err.to_string())
}

pub fn apply(statement: &mut Statement, batch: &str, evidence_id: &str, late: bool) {
    if statement.cancelled || statement.expired || statement.batch != batch {
        return;
    }
    if statement
        .revisions
        .iter()
        .any(|item| item.evidence_id == evidence_id)
    {
        return;
    }
    let revision = statement.revisions.len() as u64 + 1;
    statement.revisions.push(Amendment {
        revision,
        evidence_id: evidence_id.into(),
        text: "receipt arrived".into(),
        late,
    });
}

pub fn poll(statement: &Statement, caller: &str, after: u64) -> Result<Vec<Amendment>, String> {
    if caller != statement.subscriber {
        return Err("amendment is not visible".into());
    }
    if statement.cancelled {
        return Ok(Vec::new());
    }
    Ok(statement
        .revisions
        .iter()
        .filter(|item| item.revision > after)
        .cloned()
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f29_late_receipt_amends_once() {
        let mut statement = Statement {
            statement_id: "s1".into(),
            batch: "batch-a".into(),
            original: "missing at close".into(),
            original_status: "missing".into(),
            original_time: 10,
            subscriber: "owner".into(),
            revisions: Vec::new(),
            cancelled: false,
            expired: false,
        };
        apply(&mut statement, "batch-b", "e1", true);
        assert!(statement.revisions.is_empty());
        apply(&mut statement, "batch-a", "e1", true);
        apply(&mut statement, "batch-a", "e1", true);
        assert_eq!(statement.revisions.len(), 1);
        assert_eq!(statement.original_status, "missing");
        assert_eq!(poll(&statement, "owner", 0).unwrap().len(), 1);
        assert!(poll(&statement, "owner", 1).unwrap().is_empty());
        assert!(poll(&statement, "other", 0).is_err());
        let dir = std::env::temp_dir().join(format!("useless-f29-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        save(&dir, &statement).unwrap();
        let resumed = load(&dir, "s1").unwrap();
        assert_eq!(poll(&resumed, "owner", 0).unwrap().len(), 1);
        statement.cancelled = true;
        apply(&mut statement, "batch-a", "e2", true);
        assert_eq!(statement.revisions.len(), 1);
        let _ = fs::remove_dir_all(dir);
    }
}
