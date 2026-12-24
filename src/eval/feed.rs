//! The SQL scope is taken from the authenticated grant, never from a query.
use super::{access::Reader, cutoff, replay, report, store, window, Result};
use rusqlite::{params, Connection};
use serde_json::{json, Value};

pub(super) const MAX_PAGE: usize = 200;
const MAX_REPORT: usize = 50_000;

#[derive(Debug)]
pub(super) struct Error(pub u16, pub &'static str);

impl From<Box<dyn std::error::Error>> for Error {
    fn from(_: Box<dyn std::error::Error>) -> Self {
        Self(503, "evaluation store unavailable")
    }
}

pub(super) type Response<T> = std::result::Result<T, Error>;

#[derive(Default)]
pub(super) struct Query {
    pub since: Option<i64>,
    pub limit: Option<usize>,
    pub cursor: Option<String>,
}

impl Query {
    pub fn parse(items: impl IntoIterator<Item = (String, String)>) -> Response<Self> {
        let mut q = Self::default();
        for (key, value) in items {
            match key.as_str() {
                "since" if q.since.is_none() => {
                    q.since = Some(window(&value).map_err(|_| Error(400, "invalid time window"))?)
                }
                "cursor" if q.cursor.is_none() && !value.is_empty() && value.len() <= 256 => {
                    q.cursor = Some(value)
                }
                "limit" if q.limit.is_none() => {
                    q.limit = Some(
                        value
                            .parse::<usize>()
                            .ok()
                            .filter(|v| (1..=MAX_PAGE).contains(v))
                            .ok_or(Error(400, "limit must be 1 to 200"))?,
                    )
                }
                _ => return Err(Error(400, "invalid or duplicate parameter")),
            }
        }
        Ok(q)
    }

    fn position(&self, reader: &Reader, resource: &str) -> Response<i64> {
        let Some(cursor) = &self.cursor else {
            return Ok(0);
        };
        let bad = Error(400, "invalid cursor for this grant, resource or window");
        let decoded = hex::decode(cursor)
            .ok()
            .and_then(|data| crate::crypt::open_sealed(&reader.cursor_key, &data).ok())
            .and_then(|bytes| serde_json::from_slice::<(String, Option<i64>, i64)>(&bytes).ok())
            .filter(|(kind, since, n)| kind == resource && *since == self.since && *n >= 0)
            .ok_or(bad)?;
        Ok(decoded.2)
    }

    fn next(&self, reader: &Reader, resource: &str, position: i64) -> Result<String> {
        let data = serde_json::to_vec(&(resource, self.since, position))?;
        Ok(hex::encode(crate::crypt::seal(&reader.cursor_key, &data)?))
    }
}

pub(super) const RESOURCES: [(&str, &str); 6] = [
    ("status", "Collection settings and visible counts"),
    ("report", "Outcome, verification and latency counts"),
    ("failures", "Events needing review"),
    ("events", "Sanitized event records"),
    ("export", "Sanitized JSONL records"),
    ("cases", "Approved synthetic regression cases"),
];

pub(super) fn allowed(reader: &Reader, resource: &str) -> bool {
    match resource {
        "status" | "report" | "failures" => true,
        "events" | "export" => reader.export,
        "cases" => reader.cases,
        _ => false,
    }
}

pub(super) fn fetch(db: &Connection, reader: &Reader, resource: &str, q: Query) -> Response<Value> {
    if !RESOURCES.iter().any(|(key, _)| *key == resource) {
        return Err(Error(404, "unknown evaluation resource"));
    }
    if !allowed(reader, resource) {
        return Err(Error(403, "evaluation grant does not allow this resource"));
    }
    if (matches!(resource, "status" | "report") && (q.cursor.is_some() || q.limit.is_some()))
        || (matches!(resource, "cases" | "status") && q.since.is_some())
    {
        return Err(Error(400, "unsupported parameter for this resource"));
    }
    let config = store::settings(db)?;
    // Remote requests are read-only. Exclude rows awaiting local cleanup.
    let from = cutoff(q.since).max(store::now() - i64::from(config.retention) * 86400);
    if resource == "status" {
        return Ok(status(db, reader, &config, from)?);
    }
    let pos = q.position(reader, resource)?;
    let limit = if resource == "report" {
        MAX_REPORT
    } else {
        q.limit.unwrap_or(100)
    };
    let (items, position, more) = page(db, reader, resource, from, pos, limit)?;
    if resource == "report" {
        if more {
            return Err(Error(
                413,
                "too many events for one report, use a shorter window",
            ));
        }
        return Ok(items);
    }
    let cursor = q.next(reader, resource, position)?;
    let mut result = json!({"next_cursor":cursor,"has_more":more});
    if resource == "export" {
        result["jsonl"] = items
    } else {
        result["items"] = items
    }
    Ok(result)
}

fn status(db: &Connection, reader: &Reader, config: &store::Settings, from: i64) -> Result<Value> {
    let count: i64 = db.query_row(
        "SELECT COUNT(*) FROM feed f JOIN events e ON e.id=f.id
        WHERE f.kind='event' AND (?1 IS NULL OR f.owner=?1) AND e.utc>=?2",
        params![reader.owner, from],
        |r| r.get(0),
    )?;
    let mut value = json!({"enabled":config.enabled,"sample_percent":config.sample,
        "retention_days":config.retention,"events":count,"permissions":reader.permissions(),
        "max_page_size":MAX_PAGE,"runtime_version":env!("CARGO_PKG_VERSION")});
    if reader.cases {
        let cases: i64 = db.query_row(
            "SELECT COUNT(*) FROM feed WHERE kind='case' AND (?1 IS NULL OR owner=?1)",
            [&reader.owner],
            |r| r.get(0),
        )?;
        value["approved_cases"] = json!(cases);
    }
    Ok(value)
}

// Limit scanned rows, including successful events filtered out of failure pages.
// Advancing by sequence also catches new labels on old events.
fn page(
    db: &Connection,
    reader: &Reader,
    resource: &str,
    from: i64,
    mut pos: i64,
    limit: usize,
) -> Result<(Value, i64, bool)> {
    let sql = if resource == "cases" {
        "SELECT f.seq,f.id,c.fixture FROM feed f JOIN cases c ON c.id=f.id
         WHERE f.kind='case' AND f.seq>?1 AND (?2 IS NULL OR f.owner=?2)
         ORDER BY f.seq LIMIT ?4"
    } else {
        "SELECT f.seq,f.id,e.data FROM feed f JOIN events e ON e.id=f.id
         WHERE f.kind='event' AND f.seq>?1 AND (?2 IS NULL OR f.owner=?2) AND e.utc>=?3
         ORDER BY f.seq LIMIT ?4"
    };
    let mut statement = db.prepare(sql)?;
    let mut rows = statement.query(params![pos, reader.owner, from, limit as i64 + 1])?;
    let mut summary = report::Summary::default();
    let mut items = Vec::new();
    let mut lines = Vec::new();
    let mut more = false;
    let mut scanned = 0;
    while let Some(row) = rows.next()? {
        if scanned == limit {
            more = true;
            break;
        }
        scanned += 1;
        pos = row.get(0)?;
        let id: String = row.get(1)?;
        let data: String = row.get(2)?;
        if resource == "cases" {
            items.push(replay::case(&id, &data)?);
            continue;
        }
        let event = store::decode(&data)?;
        if event.id != id {
            return Err("invalid evaluation record".into());
        }
        match resource {
            "report" => summary.add(&event),
            "events" => items.push(json!(event)),
            "failures" if event.needs_review() => items.push(report::failure(&event)),
            "export" => {
                serde_json::to_writer(&mut lines, &event)?;
                lines.push(b'\n');
            }
            _ => {}
        }
    }
    let result = match resource {
        "report" => summary.finish(from),
        "export" => Value::String(String::from_utf8(lines)?),
        _ => Value::Array(items),
    };
    Ok((result, pos, more))
}
