//! Evaluation tokens are independent of protocol and operator credentials.
use super::{capture, store, Result};
use crate::{auth, state::Home};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub(super) const PREFIX: &str = "uev_";

#[derive(clap::ValueEnum, Clone, Copy, PartialEq)]
pub enum Scope {
    #[value(name = "self")]
    Own,
    All,
}

pub(super) struct Reader {
    pub owner: Option<String>,
    pub export: bool,
    pub cases: bool,
    pub cursor_key: [u8; 32],
}

impl Reader {
    pub fn permissions(&self) -> Vec<&'static str> {
        let mut names = vec![if self.owner.is_some() {
            "eval.read.self"
        } else {
            "eval.read.all"
        }];
        if self.export {
            names.push("eval.export");
        }
        if self.cases {
            names.push("eval.cases.read");
        }
        names
    }
}

fn accounts(home: &Home, db: &Connection) -> Result<Vec<(String, String)>> {
    let settings = store::settings(db)?;
    Ok(auth::eval_accounts(home)?
        .into_iter()
        .map(|(name, id)| (name, capture::tag(&settings.salt, "owner", &id)))
        .collect())
}

fn owner(home: &Home, db: &Connection, caller: &str) -> Result<String> {
    accounts(home, db)?
        .into_iter()
        .find(|(name, _)| name == caller)
        .map(|(_, tag)| tag)
        .ok_or_else(|| "unknown caller, enroll it first".into())
}

pub(super) fn grant(
    home: &Home,
    db: &Connection,
    caller: &str,
    scope: Scope,
    export: bool,
    cases: bool,
) -> Result<Value> {
    let tag = owner(home, db, caller)?;
    let token = format!("{PREFIX}{}", hex::encode(rand::random::<[u8; 32]>()));
    let digest: [u8; 32] = Sha256::digest(token.as_bytes()).into();
    let cursor_key = rand::random::<[u8; 32]>();
    db.execute(
        "INSERT OR REPLACE INTO readers(owner,digest,cursor_key,all_events,can_export,can_cases)
        VALUES(?1,?2,?3,?4,?5,?6)",
        params![tag, digest, cursor_key, scope == Scope::All, export, cases],
    )?;
    let reader = Reader {
        owner: (scope == Scope::Own).then_some(tag),
        export,
        cases,
        cursor_key,
    };
    Ok(json!({"caller":caller,"permissions":reader.permissions(),"token":token}))
}

pub(super) fn revoke(home: &Home, db: &Connection, caller: &str) -> Result<Value> {
    let tag = owner(home, db, caller)?;
    let removed = db.execute("DELETE FROM readers WHERE owner=?1", [tag])?;
    Ok(json!({"caller":caller,"revoked":removed==1}))
}

fn read(row: &rusqlite::Row<'_>) -> rusqlite::Result<Reader> {
    Ok(Reader {
        owner: if row.get::<_, bool>("all_events")? {
            None
        } else {
            Some(row.get("owner")?)
        },
        export: row.get("can_export")?,
        cases: row.get("can_cases")?,
        cursor_key: row.get("cursor_key")?,
    })
}

pub(super) fn list(home: &Home, db: &Connection) -> Result<Value> {
    let mut grants = Vec::new();
    for (name, tag) in accounts(home, db)? {
        if let Some(reader) = db
            .query_row("SELECT * FROM readers WHERE owner=?1", [tag], read)
            .optional()?
        {
            grants.push(json!({"caller":name,"permissions":reader.permissions()}));
        }
    }
    Ok(Value::Array(grants))
}

pub(super) fn authenticate(home: &Home, db: &Connection, token: &str) -> Result<Option<Reader>> {
    if token.len() != PREFIX.len() + 64 || !token.starts_with(PREFIX) || !auth::enabled(home) {
        return Ok(None);
    }
    let digest: [u8; 32] = Sha256::digest(token.as_bytes()).into();
    let entry = db
        .query_row("SELECT * FROM readers WHERE digest=?1", [digest], |r| {
            Ok((r.get::<_, String>("owner")?, read(r)?))
        })
        .optional()?;
    let Some((owner, reader)) = entry else {
        return Ok(None);
    };
    // A revoked enrollment stays revoked even if its display name is reused.
    Ok(accounts(home, db)?
        .iter()
        .any(|(_, tag)| tag == &owner)
        .then_some(reader))
}
