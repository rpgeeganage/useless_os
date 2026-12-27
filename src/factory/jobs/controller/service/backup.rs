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

impl Backup {
    pub(in crate::factory::jobs::controller) fn schedule(slot: u8) -> Self {
        Self { slot, sha256: None }
    }
}

// A drill restores into a private, empty database and compares every record.
// It never clears, opens or attaches the production database.
fn drill(spec: &Service, body: &Value, digest: &str) -> Result<Value, String> {
    let mut isolated = Connection::open_in_memory().map_err(db)?;
    init(&isolated)?;
    let tx = isolated.transaction().map_err(db)?;
    restore(&tx, spec, &body["records"])?;
    if json!(records(&tx, spec)?) != body["records"] {
        return Err("restore_drill_failed".into());
    }
    tx.commit().map_err(db)?;
    let mut result = summary(body, digest);
    result["restore_drill"] = json!("passed");
    Ok(result)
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

fn restore(tx: &Connection, spec: &Service, values: &Value) -> Result<(), String> {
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

fn snapshot(tx: &mut Store, spec: &Service) -> Result<BTreeMap<String, Value>, String> {
    match tx {
        Store::Local(c) => records(c, spec),
        #[cfg(feature = "team-storage")]
        Store::Server(s) => {
            let mut rows = BTreeMap::new();
            let mut after = String::new();
            let mut size = 0;
            loop {
                let page = s.page("record", &after)?;
                if page.is_empty() {
                    return Ok(rows);
                }
                for (key, data) in page {
                    size += key.len() + data.len();
                    if size > LIMIT || rows.len() >= MAX_KEYS {
                        return Err("backup_too_large".into());
                    }
                    name_of(Some(&key))?;
                    let v = serde_json::from_str(&data).map_err(|_| "invalid_service_state")?;
                    spec.check_state(&v)?;
                    after = key.clone();
                    rows.insert(key, v);
                }
            }
        }
    }
}

fn load(tx: &mut Store, spec: &Service, data: &Value) -> Result<(), String> {
    match tx {
        Store::Local(c) => restore(c, spec, data),
        #[cfg(feature = "team-storage")]
        Store::Server(s) => {
            let rows = data.as_object().ok_or("invalid_backup")?;
            if rows.len() > MAX_KEYS {
                return Err("backup_too_large".into());
            }
            s.clear_records()?;
            s.migrate(spec)?;
            for (key, value) in rows {
                name_of(Some(key))?;
                spec.check_state(value)?;
                s.put("record", key, &value.to_string())?;
            }
            Ok(())
        }
    }
}

impl Operation<'_> {
    pub(super) fn archive(&self, tx: &mut Store, op: &str, enabled: bool) -> Result<Value, String> {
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
                return drill(spec, body, &digest);
            }
            prior = Some((doc, digest));
        }
        if creating {
            // Only an approved timer may rotate its own compatible slot.
            let rotating = self.state["maintenance"] == "recovery";
            if rotating
                && prior.as_ref().is_some_and(|(doc, _)| {
                    doc["body"]["scheduled"] != true || doc["body"]["contract"] != contract
                })
            {
                return Err("backup_slot_changed".into());
            }
            if !rotating && prior.as_ref().map(|(_, h)| h) != request.sha256.as_ref() {
                return Err("backup_slot_changed".into());
            }
            if tx.count()? != spec.migrations.len() {
                return Err("backup_schema_unavailable".into());
            }
            tx.migrate(spec)?;
            let body = json!({"scheduled":rotating,"contract":contract,"operation":self.state["name"],"fingerprint":self.state["fingerprint"],
                "created_ms":now(),"records":snapshot(tx,spec)?});
            let digest = evidence::hash(body.to_string().as_bytes());
            let doc = json!({"body":body,"signature":evidence::sign_service(self.home,&digest)?});
            if doc.to_string().len() > LIMIT {
                return Err("backup_too_large".into());
            }
            evidence::verify_service(
                self.home,
                &digest,
                doc["signature"].as_str().ok_or("invalid_backup")?,
            )?;
            let result = drill(spec, &body, &digest)?;
            self.checkpoint()?;
            save(&path, &doc)?;
            return Ok(result);
        }
        let (doc, digest) = prior.ok_or("backup_missing")?;
        if request.sha256.as_ref().is_some_and(|d| d != &digest) {
            return Err("backup_slot_changed".into());
        }
        let result = drill(spec, &doc["body"], &digest)?;
        if op == "service-restore" {
            load(tx, spec, &doc["body"]["records"])?;
        }
        Ok(result)
    }
}

fn summary(body: &Value, digest: &str) -> Value {
    json!({"sha256":digest,"slot":body["contract"]["slot"],"created_ms":body["created_ms"],
        "records":body["records"].as_object().map(|m|m.len())})
}

impl Service {
    pub(in crate::factory::jobs::controller) fn portable_backup(
        &self,
        home: &Home,
        dir: &Path,
        program: &str,
        slot: u8,
    ) -> Result<Value, String> {
        if !self.valid_slot(Some(slot)) {
            return Err("backup_slot_disabled".into());
        }
        let path = dir.join(format!("services/{program}.{slot}.backup"));
        let raw = workflow::device_file(
            home,
            path.strip_prefix(&home.root)
                .map_err(error)?
                .to_str()
                .ok_or("invalid_path")?,
            LIMIT as u64,
        )?;
        let doc: Value = serde_json::from_slice(&raw).map_err(|_| "invalid_backup")?;
        let body = &doc["body"];
        let digest = evidence::hash(body.to_string().as_bytes());
        evidence::verify_service(
            home,
            &digest,
            doc["signature"].as_str().ok_or("invalid_backup")?,
        )?;
        if body["contract"]
            != json!({"scope":"operator","program":program,"slot":slot,"migrations":self.migrations})
        {
            return Err("backup_contract_changed".into());
        }
        drill(self, body, &digest)?;
        Ok(body.clone())
    }
    pub(in crate::factory::jobs::controller) fn stage_backup(
        &self,
        home: &Home,
        dir: &Path,
        program: &str,
        slot: u8,
        incoming: &Value,
    ) -> Result<Value, String> {
        use std::io::Write;
        if !self.allow_restore
            || !self.valid_slot(Some(slot))
            || incoming["contract"]["scope"] != "operator"
            || incoming["contract"]["program"] != program
            || incoming["contract"]["migrations"] != json!(self.migrations)
        {
            return Err("restore_not_authorized".into());
        }
        let folder = paths::confined_join(dir, Path::new("services"))?;
        fs::create_dir_all(&folder).map_err(error)?;
        let _guard = lease(&folder.join(format!("{program}.lock")))?.ok_or("factory_busy")?;
        let mut body = incoming.clone();
        body["contract"]["slot"] = json!(slot);
        body["scheduled"] = json!(false);
        body["operation"] = json!("import");
        body["fingerprint"] = Value::Null;
        let digest = evidence::hash(body.to_string().as_bytes());
        let result = drill(self, &body, &digest)?;
        let data =
            json!({"body":body,"signature":evidence::sign_service(home,&digest)?}).to_string();
        if data.len() > LIMIT {
            return Err("backup_too_large".into());
        }
        let mut temp = tempfile::NamedTempFile::new_in(&folder).map_err(error)?;
        temp.write_all(data.as_bytes()).map_err(error)?;
        temp.as_file().sync_all().map_err(error)?;
        temp.persist_noclobber(folder.join(format!("{program}.{slot}.backup")))
            .map_err(|_| "backup_slot_changed")?;
        Ok(result)
    }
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
