//! Private logical backups include application records and metadata only.
//! Require compare-and-swap on slot reuse.
use super::*;

const LIMIT: usize = 8 * 1024 * 1024;
const MAX_KEYS: usize = 16384;
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::factory::jobs::controller) struct Backup {
    slot: u8,
    sha256: Option<String>,
}

fn records(conn: &Connection, spec: &Service) -> Result<BTreeMap<String, Value>, String> {
    let mut stmt = conn
        .prepare("SELECT key,data FROM records ORDER BY key")
        .map_err(db)?;
    let mut rows = stmt.query([]).map_err(db)?;
    let mut entries = BTreeMap::new();
    let mut size = 0;
    while let Some(row) = rows.next().map_err(db)? {
        let key: String = row.get(0).map_err(db)?;
        let data: String = row.get(1).map_err(db)?;
        size += key.len() + data.len();
        if size > LIMIT || entries.len() >= MAX_KEYS {
            return Err("backup_too_large".into());
        }
        name_of(Some(&key))?;
        let value = serde_json::from_str(&data).map_err(|_| "invalid_service_state")?;
        spec.check_state(&value)?;
        entries.insert(key, value);
    }
    Ok(entries)
}

fn restore(tx: &rusqlite::Transaction<'_>, spec: &Service, values: &Value) -> Result<(), String> {
    let rows = values.as_object().ok_or("invalid_backup")?;
    if rows.len() > MAX_KEYS {
        return Err("backup_too_large".into());
    }
    tx.execute("DELETE FROM records", []).map_err(db)?;
    // Every check and insert, including any schema initialization, is
    // transactional. Dropping the transaction restores the original records.
    spec.migrate(tx)?;
    let mut insert = tx
        .prepare("INSERT INTO records(key,data) VALUES(?1,?2)")
        .map_err(db)?;
    for (key, data) in rows {
        name_of(Some(key))?;
        spec.check_state(data)?;
        insert.execute(params![key, data.to_string()]).map_err(db)?;
    }
    Ok(())
}

impl Operation<'_> {
    pub(super) fn archive(
        &self,
        tx: &rusqlite::Transaction<'_>,
        op: &str,
        enabled: bool,
    ) -> Result<Value, String> {
        let spec = self.program.service.as_ref().ok_or("service_disabled")?;
        let request = self
            .request
            .backup
            .as_ref()
            .ok_or("invalid_backup_request")?;
        if !(1..=spec.backup_slots).contains(&request.slot) {
            return Err("backup_slot_disabled".into());
        }
        if op == "service-restore" && (!spec.allow_restore || enabled || request.sha256.is_none()) {
            return Err("restore_requires_stopped_service_and_digest".into());
        }
        let program = &self.request.program;
        let folder = paths::confined_join(self.dir, Path::new("services"))?;
        let path = paths::confined_join(
            &folder,
            Path::new(&format!("{program}.{}.backup", request.slot)),
        )?;
        let scope = self
            .dir
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("invalid_scope")?;
        let contract = json!({"scope":scope,"program":program,"slot":request.slot,"migrations":spec.migrations});
        let creating = op == "service-backup";
        let mut prior = None;
        if path.try_exists().map_err(error)? {
            let relative = path
                .strip_prefix(&self.home.root)
                .map_err(error)?
                .to_str()
                .ok_or("invalid_path")?;
            let raw = workflow::device_file(self.home, relative, LIMIT as u64)?;
            let doc: Value = serde_json::from_slice(&raw).map_err(|_| "invalid_backup")?;
            let body = &doc["body"];
            let digest = evidence::hash(body.to_string().as_bytes());
            evidence::verify_service(
                self.home,
                &digest,
                doc["signature"].as_str().ok_or("invalid_backup")?,
            )?;
            if body["contract"] != contract && !creating {
                return Err("backup_contract_changed".into());
            }
            if body["contract"]["scope"] != scope
                || body["contract"]["program"] != *program
                || body["contract"]["slot"] != request.slot
            {
                return Err("backup_scope_changed".into());
            }
            if creating
                && body["operation"] == self.state["name"]
                && body["fingerprint"] == self.state["fingerprint"]
            {
                return Ok(summary(body, &digest));
            }
            prior = Some((doc, digest));
        }
        if creating {
            if prior.as_ref().map(|(_, h)| h) != request.sha256.as_ref() {
                return Err("backup_slot_changed".into());
            }
            let count: i64 = tx
                .query_row("SELECT count(*) FROM migrations", [], |row| row.get(0))
                .map_err(db)?;
            if count != spec.migrations.len() as i64 {
                return Err("backup_schema_unavailable".into());
            }
            spec.migrate(tx)?;
            let body = json!({"contract":contract,"operation":self.state["name"],"fingerprint":self.state["fingerprint"],
                "created_ms":now(),"records":records(tx,spec)?});
            let digest = evidence::hash(body.to_string().as_bytes());
            let doc = json!({"body":body,"signature":evidence::sign_service(self.home,&digest)?});
            if doc.to_string().len() > LIMIT {
                return Err("backup_too_large".into());
            }
            self.checkpoint()?;
            save(&path, &doc)?;
            return Ok(summary(&body, &digest));
        }
        let (doc, digest) = prior.ok_or("backup_missing")?;
        if request.sha256.as_ref().is_some_and(|d| d != &digest) {
            return Err("backup_slot_changed".into());
        }
        if op == "service-restore" {
            restore(tx, spec, &doc["body"]["records"])?;
        }
        Ok(summary(&doc["body"], &digest))
    }
}

fn summary(body: &Value, digest: &str) -> Value {
    json!({"sha256":digest,"slot":body["contract"]["slot"],"created_ms":body["created_ms"],
        "records":body["records"].as_object().map(|m|m.len())})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incomplete_restore_keeps_the_original_record() {
        let mut conn = Connection::open_in_memory().unwrap();
        init(&conn).unwrap();
        let spec: Service =
            serde_json::from_value(json!({"routes":[],"migrations":[{"field":"n","default":0}],
            "health":{"request":{"method":"GET","path":"/a","key":"a"},"expect":{}}}))
            .unwrap();
        conn.execute("INSERT INTO records VALUES('original','{}')", [])
            .unwrap();
        let bad = json!({"first":{"n":1},"second":{"wrong":2}});
        assert!(restore(&conn.transaction().unwrap(), &spec, &bad).is_err());
        assert_eq!(
            conn.query_row("SELECT key FROM records", [], |r| r.get::<_, String>(0))
                .unwrap(),
            "original"
        );
    }
}
