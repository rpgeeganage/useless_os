//! An authenticated program API. Useless OS owns routing and SQLite state.
//! Application bytes run only in the normal verified worker sandbox.
mod backup;
use super::*;
pub(super) use backup::Backup;
use rusqlite::{params, Connection, OptionalExtension};

#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    method: String,
    path: String,
    key: String,
    #[serde(default)]
    body: Value,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Route {
    method: String,
    path: String,
    pipeline: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Migration {
    field: String,
    default: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Health {
    request: Request,
    expect: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Service {
    #[serde(default)]
    backup_slots: u8,
    #[serde(default)]
    allow_restore: bool,
    #[serde(default)]
    canary_traffic: bool,
    routes: Vec<Route>,
    migrations: Vec<Migration>,
    health: Health,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    response: Value,
    state: Option<Value>,
}

impl Service {
    pub(super) fn summary(&self) -> Value {
        let mut ops = vec!["service-start", "service-status", "request", "service-stop"];
        if self.backup_slots > 0 {
            ops.extend(["service-backup", "service-verify"]);
        }
        if self.allow_restore {
            ops.push("service-restore");
        }
        json!({"routes":self.routes,"migrations":self.migrations.len(),"transport":"agent","operations":ops,
            "backup_slots":self.backup_slots,"canary_traffic":self.canary_traffic})
    }
    pub(super) fn valid(&self, p: &Program) -> bool {
        let mut fields = BTreeSet::new();
        let mut routes = BTreeSet::new();
        !p.health.is_empty()
            && self.backup_slots <= 8
            && (!self.allow_restore || self.backup_slots > 0)
            && (!self.canary_traffic || p.canary.is_some())
            && (1..=12).contains(&self.routes.len())
            && self.routes.iter().all(|r| {
                matches!(r.method.as_str(), "GET" | "POST")
                    && routes.insert((&r.method, &r.path))
                    && r.path.starts_with('/')
                    && r.path.len() <= 96
                    && r.path[1..].split('/').all(|s| name_of(Some(s)).is_ok())
                    && p.pipelines.contains(&r.pipeline)
            })
            && self.migrations.len() <= 16
            && self.migrations.iter().all(|m| {
                name_of(Some(&m.field)).is_ok()
                    && fields.insert(&m.field)
                    && !m.default.is_object()
                    && !m.default.is_array()
                    && m.default.to_string().len() <= 128
            })
            && self.health.request.method == "GET"
            && self.route(&self.health.request).is_ok()
            && self.health.expect.to_string().len() <= 2048
    }
    fn route(&self, req: &Request) -> Result<&Route, String> {
        name_of(Some(&req.key))?;
        if req.body.to_string().len() > 2048 {
            return Err("request_too_large".into());
        }
        self.routes
            .iter()
            .find(|r| r.method == req.method && r.path == req.path)
            .ok_or_else(|| "unknown_service_route".into())
    }
    fn defaults(&self) -> Value {
        let mut data = json!({});
        for m in &self.migrations {
            data[&m.field] = m.default.clone();
        }
        data
    }
    fn check_state(&self, state: &Value) -> Result<(), String> {
        if state.as_object().map(|m| m.len()) != Some(self.migrations.len())
            || state.to_string().len() > 4096
            || self.migrations.iter().any(|m| {
                state
                    .get(&m.field)
                    .is_none_or(|v| v.is_array() || v.is_object())
            })
        {
            return Err("invalid_service_state".into());
        }
        Ok(())
    }
    fn migrate(&self, tx: &rusqlite::Transaction<'_>) -> Result<(), String> {
        let prior: Vec<String> = tx
            .prepare("SELECT definition FROM migrations ORDER BY id")
            .map_err(db)?
            .query_map([], |r| r.get(0))
            .map_err(db)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db)?;
        let changes = self
            .migrations
            .iter()
            .map(|m| json!(m).to_string())
            .collect::<Vec<_>>();
        if !changes.starts_with(&prior) {
            return Err("migration_history_changed".into());
        }
        for (idx, m) in self.migrations.iter().enumerate().skip(prior.len()) {
            tx.execute(
                "UPDATE records SET data=json_set(data,?1,json(?2))",
                params![format!("$.{}", m.field), m.default.to_string()],
            )
            .map_err(db)?;
            tx.execute(
                "INSERT INTO migrations(id,definition) VALUES(?1,?2)",
                params![idx as i64, &changes[idx]],
            )
            .map_err(db)?;
        }
        let size: i64 = tx
            .query_row(
                "SELECT coalesce(max(length(cast(data AS blob))),0) FROM records",
                [],
                |r| r.get(0),
            )
            .map_err(db)?;
        if size > 4096 {
            return Err("migration_size_limit".into());
        }
        Ok(())
    }
}

fn db(_: rusqlite::Error) -> String {
    "service_storage_error".into()
}
fn init(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "PRAGMA trusted_schema=OFF;
        PRAGMA max_page_count=4096;
        CREATE TABLE IF NOT EXISTS migrations(id INTEGER PRIMARY KEY,definition TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS records(key TEXT PRIMARY KEY,data TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS service(id INTEGER PRIMARY KEY, pin TEXT, policy TEXT);
        CREATE TABLE IF NOT EXISTS receipts(name TEXT PRIMARY KEY, fingerprint TEXT, result TEXT);",
    )
    .map_err(db)
}
fn stored(conn: &Connection, name: &str, fingerprint: &Value) -> Result<Option<Value>, String> {
    let receipt: Option<(String, String)> = conn
        .query_row(
            "SELECT fingerprint,result FROM receipts WHERE name=?1",
            [name],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(db)?;
    receipt
        .map(|(prior, data)| {
            if fingerprint != &prior {
                return Err("operation_name_conflict".into());
            }
            serde_json::from_str(&data).map_err(|_| "invalid_service_receipt".into())
        })
        .transpose()
}

impl Operation<'_> {
    pub(super) fn api_probe(&mut self, set: &Value, label: &str) -> Result<(), String> {
        let spec = self.program.service.as_ref().ok_or("service_disabled")?;
        let req = spec.health.request.clone();
        let expect = spec.health.expect.clone();
        let initial = spec.defaults();
        if self
            .service_request(set, &format!("{label}-api"), &req, initial)?
            .response
            != expect
        {
            return Err("service_health_failed".into());
        }
        Ok(())
    }
    fn service_request(
        &mut self,
        set: &Value,
        stage: &str,
        request: &Request,
        state: Value,
    ) -> Result<Reply, String> {
        let spec = self.program.service.as_ref().ok_or("service_disabled")?;
        let pipeline = spec.route(request)?.pipeline.clone();
        let input = json!({"request":request,"state":state}).to_string();
        let raw = self.invoke(stage, set, &pipeline, &input, None)?;
        let reply: Reply = serde_json::from_str(&raw).map_err(|_| "invalid_service_reply")?;
        if reply.response.to_string().len() > 4096
            || (request.method == "GET" && reply.state.is_some())
        {
            return Err("invalid_service_reply".into());
        }
        if request.method == "POST" {
            self.program
                .service
                .as_ref()
                .ok_or("service_disabled")?
                .check_state(reply.state.as_ref().ok_or("missing_service_state")?)?;
        }
        Ok(reply)
    }
    fn sample_service(&self, r: &Value, outcome: &Result<String, String>) -> Result<(), String> {
        let key = &self.request.program;
        let release = file(self.dir, "releases", key)?;
        let gate = self
            .program
            .canary
            .as_ref()
            .ok_or("canary_policy_changed")?;
        canary::observe(&release, self.dir, key, gate, r, &self.state, outcome)
    }
    fn database(&self) -> Result<PathBuf, String> {
        let dir = paths::confined_join(self.dir, Path::new("services"))?;
        let name = format!("{}.sqlite", self.request.program);
        paths::confined_join(&dir, Path::new(&name))
    }
    fn restore_receipt(&mut self, conn: &Connection) -> Result<bool, String> {
        let name = self.state["name"].as_str().ok_or("invalid_operation")?;
        let Some(receipt) = stored(conn, name, &self.state["fingerprint"])? else {
            return Ok(false);
        };
        self.state["service"] = receipt["service"].clone();
        self.state["output"] = receipt["output"].clone();
        self.state["changes"] = receipt["changes"].clone();
        Ok(true)
    }
    pub(super) fn recover_service_write(&mut self) -> Result<bool, String> {
        let path = self.database()?;
        if !path.try_exists().map_err(error)? {
            return Ok(false);
        }
        let _guard = lease(&path.with_extension("lock"))?.ok_or("factory_busy")?;
        let conn = Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(db)?;
        self.restore_receipt(&conn)
    }
    pub(super) fn service(&mut self, r: &Value, op: &str) -> Result<(), String> {
        let key = self.request.program.clone();
        let path = self.database()?;
        let _guard = lease(&path.with_extension("lock"))?.ok_or("factory_busy")?;
        if !path.try_exists().map_err(error)? {
            let dir = path.parent().ok_or("invalid_service_path")?;
            paths::open_write_new(dir, Path::new(&format!("{key}.sqlite"))).map_err(error)?;
        }
        let mut conn = Connection::open(&path).map_err(db)?;
        init(&conn)?;
        let name = self.state["name"]
            .as_str()
            .ok_or("invalid_operation")?
            .to_string();
        if self.restore_receipt(&conn)? {
            if self.state["service"]["candidate"] == true
                && self.sample_service(r, &Ok(String::new())).is_err()
            {
                self.state["service"]["sample_pending"] = json!(true);
            }
            return Ok(());
        }
        // Receipts bridge an interruption between the SQLite commit and
        // the terminal operation journal. Drop only receipts already journaled.
        let mut finished = vec![];
        {
            let mut stmt = conn
                .prepare("SELECT name FROM receipts ORDER BY rowid LIMIT 32")
                .map_err(db)?;
            for item in stmt.query_map([], |r| r.get::<_, String>(0)).map_err(db)? {
                let op = item.map_err(db)?;
                if !read(&file(self.dir, "operations", &op)?)?["finished_ms"].is_null() {
                    finished.push(op);
                }
            }
        }
        for op in finished {
            conn.execute("DELETE FROM receipts WHERE name=?1", [op])
                .map_err(db)?;
        }
        let mut output = Value::Null;
        let tx = conn.transaction().map_err(db)?;
        let enabled: Option<(String, String)> = tx
            .query_row("SELECT pin,policy FROM service WHERE id=1", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .optional()
            .map_err(db)?;
        let pin = self.state["pin"]
            .as_str()
            .ok_or("invalid_program")?
            .to_owned();
        let active = enabled
            .as_ref()
            .is_some_and(|(p, b)| p == &pin && b == &self.bundle.policy_hash);
        let healthy = r["health"] != "failed" && !r["current"].is_null();
        let mut backup = None;
        let mut selected = &r["current"];
        let phase = match op {
            "service-backup" | "service-verify" | "service-restore" => {
                backup = Some(self.archive(&tx, op, enabled.is_some())?);
                if enabled.is_none() {
                    "stopped"
                } else if active && healthy {
                    "active"
                } else {
                    "blocked"
                }
            }
            "service-stop" => {
                tx.execute("DELETE FROM service WHERE id=1", [])
                    .map_err(db)?;
                "stopped"
            }
            "service-status" => {
                if enabled.is_none() {
                    "stopped"
                } else if active && healthy {
                    "active"
                } else {
                    "blocked"
                }
            }
            "service-start" => {
                if !healthy || !r["candidate"].is_null() {
                    return Err("stable_release_required".into());
                }
                self.program
                    .service
                    .as_ref()
                    .ok_or("service_disabled")?
                    .migrate(&tx)?;
                self.probes(&r["current"], "service-start")?;
                tx.execute(
                    "INSERT OR REPLACE INTO service(id,pin,policy) VALUES(1,?1,?2)",
                    params![pin, &self.bundle.policy_hash],
                )
                .map_err(db)?;
                "active"
            }
            "request" => {
                if !active || !healthy {
                    return Err("service_inactive".into());
                }
                let spec = self.program.service.as_ref().ok_or("service_disabled")?;
                let req = self.request.api.clone().ok_or("missing_api_request")?;
                let prior: Option<String> = tx
                    .query_row("SELECT data FROM records WHERE key=?1", [&req.key], |row| {
                        row.get(0)
                    })
                    .optional()
                    .map_err(db)?;
                let state = match prior {
                    Some(s) => serde_json::from_str(&s).map_err(|_| "invalid_service_state")?,
                    None => spec.defaults(),
                };
                spec.check_state(&state)?;
                // Route the entire record to one worker for this step. Never
                // duplicate a POST as shadow traffic or retry it on a fallback.
                if spec.canary_traffic {
                    selected = route(r, &req.key);
                }
                let reply = self.service_request(selected, "service", &req, state);
                if let Err(reason) = &reply {
                    if selected == &r["candidate"] {
                        self.sample_service(r, &Err(reason.clone()))?;
                    }
                }
                let result = reply?;
                if req.method == "POST" {
                    let next = result.state.ok_or("missing_service_state")?;
                    tx.execute(
                        "INSERT OR REPLACE INTO records(key,data) VALUES(?1,?2)",
                        params![req.key, next.to_string()],
                    )
                    .map_err(db)?;
                }
                output = result.response;
                "active"
            }
            _ => return Err("invalid_service_operation".into()),
        };
        self.checkpoint()?;
        let path = file(self.dir, "releases", &key)?;
        let _publish = lease(&path.with_extension("lock"))?.ok_or("factory_busy")?;
        if generation(&read(&path)?) != generation(r) {
            return Err("release_changed".into());
        }
        let count: i64 = tx
            .query_row("SELECT count(*) FROM migrations", [], |row| row.get(0))
            .map_err(db)?;
        let mut service = json!({"status":phase,"applied_migrations":count,"transport":"agent"});
        if let Some(info) = backup {
            service["backup"] = info;
            service["backup_action"] = json!(op);
        }
        if op == "request" {
            service["candidate"] = json!(selected == &r["candidate"]);
        }
        let receipt = json!({"service":service,"output":output,"changes":selected});
        tx.execute(
            "INSERT INTO receipts(name,fingerprint,result) VALUES(?1,?2,?3)",
            params![
                name,
                self.state["fingerprint"].as_str(),
                receipt.to_string()
            ],
        )
        .map_err(db)?;
        tx.commit().map_err(db)?;
        self.state["service"] = service;
        self.state["output"] = output;
        self.state["changes"] = selected.clone();
        drop(_publish);
        if self.state["service"]["candidate"] == true {
            // The write is already durable. A failed metrics write must never
            // turn a successful POST into a request for resubmission.
            if self.sample_service(r, &Ok(String::new())).is_err() {
                self.state["service"]["sample_pending"] = json!(true);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn test_schema() -> Service {
        serde_json::from_value(
            json!({"routes":[],"migrations":[{"field":"total","default":0}],
            "health":{"request":{"method":"GET","path":"/read","key":"check"},"expect":0}}),
        )
        .unwrap()
    }
    #[test]
    fn interrupted_migration_reopens_without_partial_records() {
        const ENV: &str = "USELESS_TEST_INTERRUPTED_MIGRATION_DIR";
        if let Some(root) = std::env::var_os(ENV) {
            let mut conn = Connection::open(Path::new(&root).join("state.sqlite")).unwrap();
            conn.execute_batch("PRAGMA cache_size=1;").unwrap();
            let tx = conn.transaction().unwrap();
            test_schema().migrate(&tx).unwrap();
            // Exit the child before SQLite commit, skipping Rust destructors.
            std::process::exit(73);
        }
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("state.sqlite");
        let conn = Connection::open(&path).unwrap();
        init(&conn).unwrap();
        conn.execute_batch(
            "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<800)
            INSERT INTO records SELECT 'order-'||i,'{}' FROM n;",
        )
        .unwrap();
        drop(conn);
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("interrupted_migration_reopens_without_partial_records")
            .env(ENV, folder.path())
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(73));
        let mut conn = Connection::open(&path).unwrap();
        assert_eq!(
            conn.query_row("SELECT count(*) FROM records WHERE data='{}'", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            800
        );
        assert_eq!(
            conn.query_row("SELECT count(*) FROM migrations", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        let tx = conn.transaction().unwrap();
        test_schema().migrate(&tx).unwrap();
        tx.commit().unwrap();
        assert_eq!(
            conn.query_row(
                "SELECT count(*) FROM records WHERE json_extract(data,'$.total')=0",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            800
        );
    }
    #[test]
    fn sqlite_full_during_migration_rolls_back_and_allows_retry() {
        let mut conn = Connection::open_in_memory().unwrap();
        init(&conn).unwrap();
        conn.execute_batch(
            "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<800)
            INSERT INTO records SELECT 'order-'||i,'{}' FROM n;",
        )
        .unwrap();
        let pages: i64 = conn
            .query_row("PRAGMA page_count", [], |r| r.get(0))
            .unwrap();
        conn.pragma_update(None, "max_page_count", pages).unwrap();
        let mut spec = test_schema();
        spec.migrations[0].default = json!("x".repeat(80));
        assert_eq!(
            spec.migrate(&conn.transaction().unwrap()).unwrap_err(),
            "service_storage_error"
        );
        assert_eq!(
            conn.query_row("SELECT count(*) FROM records WHERE data='{}'", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            800
        );
        assert_eq!(
            conn.query_row("SELECT count(*) FROM migrations", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        init(&conn).unwrap();
        let tx = conn.transaction().unwrap();
        spec.migrate(&tx).unwrap();
        tx.commit().unwrap();
    }

    #[test]
    fn migrations_are_transactional_and_append_only() {
        let mut conn = Connection::open_in_memory().unwrap();
        init(&conn).unwrap();
        conn.execute("INSERT INTO records VALUES('k','{}')", [])
            .unwrap();
        let mut spec: Service = serde_json::from_value(
            json!({"routes":[],"migrations":[{"field":"total","default":0}],
            "health":{"request":{"method":"GET","path":"/read","key":"check"},"expect":0}}),
        )
        .unwrap();
        {
            let tx = conn.transaction().unwrap();
            spec.migrate(&tx).unwrap();
        } // failed health check
        let data = |c: &Connection| {
            c.query_row("SELECT data FROM records", [], |r| r.get::<_, String>(0))
                .unwrap()
        };
        assert_eq!(data(&conn), "{}");
        let tx = conn.transaction().unwrap();
        spec.migrate(&tx).unwrap();
        spec.migrate(&tx).unwrap();
        tx.commit().unwrap();
        assert_eq!(data(&conn), r#"{"total":0}"#);
        spec.migrations[0].default = json!(42);
        assert_eq!(
            spec.migrate(&conn.transaction().unwrap()).unwrap_err(),
            "migration_history_changed"
        );
        assert!(spec.check_state(&json!({"extra":"key"})).is_err());
    }
}
