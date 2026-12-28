//! An authenticated program API. Useless OS owns routing and transactional state.
//! Application bytes run only in the normal verified worker sandbox.
mod backup;
mod storage;
#[cfg(feature = "team-storage")]
mod team;
use super::*;
pub(super) use backup::Backup;
use rusqlite::{params, Connection, OptionalExtension};
use storage::{Storage, Store};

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
/// One write on a disposable state generation, then readback through health.request.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rehearsal {
    request: Request,
    response: Value,
    state: Value,
    readback: Value,
}
const REHEARSAL_STAGES: [&str; 3] = [
    "accept-state:start",
    "accept-state:write",
    "accept-state:readback",
];
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Service {
    #[serde(default)]
    storage: Storage,
    #[serde(default)]
    backup_slots: u8,
    #[serde(default)]
    allow_restore: bool,
    #[serde(default)]
    canary_traffic: bool,
    routes: Vec<Route>,
    migrations: Vec<Migration>,
    health: Health,
    rehearsal: Option<Rehearsal>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    response: Value,
    state: Option<Value>,
}

impl Service {
    pub(super) fn valid_slot(&self, slot: Option<u8>) -> bool {
        slot.is_some_and(|v| (1..=self.backup_slots).contains(&v))
    }
    pub(super) fn summary(&self) -> Value {
        let mut ops = vec!["service-start", "service-status", "request", "service-stop"];
        if self.backup_slots > 0 {
            ops.extend(["service-backup", "service-verify"]);
        }
        if self.allow_restore {
            ops.push("service-restore");
        }
        json!({"storage":self.storage.backend(),"routes":self.routes,"migrations":self.migrations.len(),"transport":"agent","operations":ops,
            "backup_slots":self.backup_slots,"canary_traffic":self.canary_traffic})
    }
    pub(super) fn storage_check(&self, home: &Home) -> Result<(), String> {
        self.storage.check(home)
    }
    pub(super) fn valid(&self, p: &Program) -> bool {
        let mut fields = BTreeSet::new();
        let mut routes = BTreeSet::new();
        self.storage.valid()
            && !p.health.is_empty()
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
            && self.rehearsal.as_ref().is_none_or(|r| {
                r.request.method == "POST"
                    && r.request.key == self.health.request.key
                    && self.route(&r.request).is_ok()
                    && self.check_state(&r.state).is_ok()
                    && r.state != self.defaults()
                    && r.response.to_string().len() <= 2048
                    && r.readback.to_string().len() <= 2048
            })
    }
    pub(super) fn rehearses(&self, stage: &str) -> bool {
        self.rehearsal.is_some() && REHEARSAL_STAGES.contains(&stage)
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
    fn reply(&self, request: &Request, raw: &str) -> Result<Reply, String> {
        let reply: Reply = serde_json::from_str(raw).map_err(|_| "invalid_service_reply")?;
        if reply.response.to_string().len() > 4096
            || (request.method == "GET" && reply.state.is_some())
        {
            return Err("invalid_service_reply".into());
        }
        if request.method == "POST" {
            self.check_state(reply.state.as_ref().ok_or("missing_service_state")?)?;
        }
        Ok(reply)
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
    fn migrate(&self, tx: &Connection) -> Result<(), String> {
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
        if label == "accept" {
            self.rehearse(set)?;
        }
        Ok(())
    }
    fn rehearse(&mut self, set: &Value) -> Result<(), String> {
        if self
            .program
            .service
            .as_ref()
            .is_none_or(|s| s.rehearsal.is_none())
        {
            return Ok(());
        }
        // The probe needs its own copy of the definition while workers update self.
        let (owner, digest) = Program::load(self.home, &self.request.program)?;
        if self.state["pin"] != owner.identity(self.home, &digest)? {
            return Err("program_changed".into());
        }
        let spec = owner.service.ok_or("service_disabled")?;
        let probe = spec.rehearsal.as_ref().ok_or("service_disabled")?;
        let release = file(self.dir, "releases", &self.request.program)?;
        let base = self.state["base"].clone();
        let previous = read(&release)?["current"].clone();
        let mut edges = BTreeSet::new();
        for req in [&probe.request, &spec.health.request] {
            let pipeline = spec.route(req)?.pipeline.clone();
            if !set[&pipeline].is_string() {
                return Err("rehearsal_edge_missing".into());
            }
            for chain in &self.program.integration {
                for pair in chain
                    .path
                    .windows(2)
                    .filter(|pair| pair.contains(&pipeline))
                {
                    if pair.iter().any(|k| !set[k].is_string()) {
                        return Err("rehearsal_edge_missing".into());
                    }
                    edges.insert(pair.to_vec());
                }
            }
            edges.insert(vec![pipeline]);
        }
        let identify = || {
            if generation(&read(&release)?) != &base {
                return Err("release_changed".into());
            }
            Ok(evidence::hash(json!([base, set]).to_string().as_bytes()))
        };
        let mut summary = rehearse_state(&spec, probe, identify, |stage, req, state| {
            self.service_request(set, stage, req, state)
        })?;
        summary["edges"] = json!(edges.into_iter().take(12).collect::<Vec<_>>());
        summary["previous_sha256"] = if previous.is_null() {
            Value::Null
        } else {
            json!(evidence::hash(previous.to_string().as_bytes()))
        };
        self.state["service"] = json!({"rehearsal":summary});
        save(self.path, &self.state)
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
        self.program
            .service
            .as_ref()
            .ok_or("service_disabled")?
            .reply(request, &raw)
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
    fn restore_receipt(&mut self, conn: &mut Store) -> Result<bool, String> {
        let name = self.state["name"].as_str().ok_or("invalid_operation")?;
        let Some(receipt) = conn.receipt(name, &self.state["fingerprint"])? else {
            return Ok(false);
        };
        self.state["service"] = receipt["service"].clone();
        self.state["output"] = receipt["output"].clone();
        self.state["changes"] = receipt["changes"].clone();
        Ok(true)
    }
    pub(super) fn recover_service_write(&mut self) -> Result<bool, String> {
        let path = self.database()?;
        if self
            .program
            .service
            .as_ref()
            .is_some_and(|spec| matches!(spec.storage, Storage::Sqlite))
            && !path.try_exists().map_err(error)?
        {
            return Ok(false);
        }
        let _guard = lease(&path.with_extension("lock"))?.ok_or("factory_busy")?;
        let mut tx = Store::open(self, &path)?;
        self.restore_receipt(&mut tx)
    }
    pub(super) fn service(&mut self, r: &Value, op: &str) -> Result<(), String> {
        let key = self.request.program.clone();
        let path = self.database()?;
        let _guard = lease(&path.with_extension("lock"))?.ok_or("factory_busy")?;
        let mut tx = Store::open(self, &path)?;
        let name = self.state["name"]
            .as_str()
            .ok_or("invalid_operation")?
            .to_string();
        if self.restore_receipt(&mut tx)? {
            if self.state["service"]["candidate"] == true
                && self.sample_service(r, &Ok(String::new())).is_err()
            {
                self.state["service"]["sample_pending"] = json!(true);
            }
            return Ok(());
        }
        tx.prune(self.dir)?;
        let mut output = Value::Null;
        let enabled = tx.active()?;
        let pin = self.state["pin"]
            .as_str()
            .ok_or("invalid_program")?
            .to_owned();
        let active = enabled
            .as_ref()
            .is_some_and(|(p, b)| p == &pin && b == &self.bundle.policy_hash);
        let healthy = lifecycle::state(self.dir, &key)? == "enabled"
            && r["health"] != "failed"
            && !r["current"].is_null();
        let mut backup = None;
        let mut selected = &r["current"];
        let phase = match op {
            "service-backup" | "service-verify" | "service-restore" => {
                backup = Some(self.archive(&mut tx, op, enabled.is_some())?);
                if enabled.is_none() {
                    "stopped"
                } else if active && healthy {
                    "active"
                } else {
                    "blocked"
                }
            }
            "service-stop" => {
                tx.activate(None)?;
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
                tx.migrate(self.program.service.as_ref().ok_or("service_disabled")?)?;
                self.probes(&r["current"], "service-start")?;
                tx.activate(Some((&pin, &self.bundle.policy_hash)))?;
                "active"
            }
            "request" => {
                if !active || !healthy {
                    return Err("service_inactive".into());
                }
                let spec = self.program.service.as_ref().ok_or("service_disabled")?;
                let req = self.request.api.clone().ok_or("missing_api_request")?;
                let prior = tx.get(&req.key)?;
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
                    tx.put(&req.key, &next)?;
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
        let count = tx.count()?;
        let mut service = json!({"status":phase,"applied_migrations":count,"transport":"agent",
            "storage":self.program.service.as_ref().ok_or("service_disabled")?.storage.backend()});
        if let Some(info) = backup {
            service["backup"] = info;
            service["backup_action"] = json!(op);
        }
        if op == "request" {
            service["candidate"] = json!(selected == &r["candidate"]);
        }
        let receipt = json!({"service":service,"output":output,"changes":selected});
        tx.finish(
            &name,
            self.state["fingerprint"]
                .as_str()
                .ok_or("invalid_operation")?,
            &receipt,
        )?;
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

/// Drives one write through a scratch SQLite file. Failure drops only that file.
fn rehearse_state(
    spec: &Service,
    probe: &Rehearsal,
    mut identify: impl FnMut() -> Result<String, String>,
    mut call: impl FnMut(&str, &Request, Value) -> Result<Reply, String>,
) -> Result<Value, String> {
    let folder = tempfile::tempdir().map_err(error)?;
    let path = folder.path().join("rehearsal.sqlite");
    let key = &probe.request.key;
    let identity = identify()?;
    let open = |identify: &mut dyn FnMut() -> Result<String, String>| {
        let mut tx = Store::scratch(&path)?;
        if tx.active()?.map(|(pin, _)| pin) != Some(identify()?) {
            return Err("rehearsal_generation_changed".to_owned());
        }
        Ok(tx)
    };
    let load = |tx: &mut Store| -> Result<Value, String> {
        serde_json::from_str(&tx.get(key)?.ok_or("rehearsal_state_missing")?)
            .map_err(|_| "invalid_service_state".into())
    };
    let mut tx = Store::scratch(&path)?;
    tx.migrate(spec)?;
    tx.activate(Some((&identity, "rehearsal")))?;
    tx.put(key, &spec.defaults())?;
    tx.commit_scratch()?;

    let mut tx = open(&mut identify)?;
    let start = load(&mut tx)?;
    drop(tx);
    if start != spec.defaults()
        || call(REHEARSAL_STAGES[0], &spec.health.request, start.clone())?.response
            != spec.health.expect
    {
        return Err("rehearsal_start_failed".into());
    }

    let fingerprint = json!(evidence::hash(json!(probe.request).to_string().as_bytes()));
    let mut write = || -> Result<Value, String> {
        let mut tx = open(&mut identify)?;
        if let Some(saved) = tx.receipt("write", &fingerprint)? {
            return Ok(saved);
        }
        if load(&mut tx)? != start {
            return Err("rehearsal_state_changed".into());
        }
        let reply = call(REHEARSAL_STAGES[1], &probe.request, start.clone())?;
        let next = reply.state.ok_or("missing_service_state")?;
        if next != probe.state || reply.response != probe.response {
            return Err("rehearsal_write_failed".into());
        }
        tx.put(key, &next)?;
        let saved = json!({"response":reply.response});
        tx.finish(
            "write",
            fingerprint.as_str().ok_or("invalid_operation")?,
            &saved,
        )?;
        Ok(saved)
    };
    // A lost reply after commit is recovered from the durable receipt.
    let first = write()?;
    if write()? != first {
        return Err("rehearsal_duplicate_failed".into());
    }

    let mut tx = open(&mut identify)?;
    let stored = load(&mut tx)?;
    let receipt = tx.receipt("write", &fingerprint)?;
    drop(tx);
    if receipt.as_ref() != Some(&first) {
        return Err("rehearsal_readback_missing".into());
    }
    if stored != probe.state {
        return Err("rehearsal_state_changed".into());
    }
    let observed = call(REHEARSAL_STAGES[2], &spec.health.request, stored.clone())?.response;
    if observed.is_null() || observed != probe.readback {
        return Err("rehearsal_readback_failed".into());
    }
    if identify()? != identity {
        return Err("rehearsal_generation_changed".into());
    }
    Ok(
        json!({"status":"passed","storage":"sqlite","writes":1,"duplicates":1,"restart":true,
        "generation_sha256":identity,"state_sha256":evidence::hash(stored.to_string().as_bytes())}),
    )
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
    fn counter_program() -> Value {
        let read = json!({"method":"GET","path":"/total","key":"orders"});
        let write = json!({"method":"POST","path":"/total","key":"orders","body":1});
        let routes: Vec<Value> = ["GET", "POST"]
            .iter()
            .map(|m| json!({"method":m,"path":"/total","pipeline":"counter"}))
            .collect();
        json!({"pipelines":["counter"],"isolation":"container","health":{"counter":{"input":"ok","expect":"ok"}},
            "service":{"routes":routes,"migrations":[{"field":"total","default":0}],
            "health":{"request":read,"expect":{"total":0}},
            "rehearsal":{"request":write,"response":{"total":1},"state":{"total":1},"readback":{"total":1}}}})
    }

    fn counter(input: &str, step: i64, lost_read: bool) -> Result<String, String> {
        let Ok(packet) = serde_json::from_str::<Value>(input) else {
            return Ok(input.to_owned());
        };
        let total = packet["state"]["total"].as_i64().unwrap();
        Ok(if packet["request"]["method"] == "POST" {
            let next = json!({"total":total + step});
            json!({"response":next,"state":next})
        } else if lost_read && total > 0 {
            json!({"response":null})
        } else {
            json!({"response":{"total":total}})
        }
        .to_string())
    }

    #[test]
    fn uos_b03_stateful_rehearsal_counts_once_in_scratch_state() {
        let f = fixture::Fixture::new(counter_program());
        let writes = std::rc::Rc::new(std::cell::Cell::new(0));
        let seen = writes.clone();
        f.worker(move |_, _, input| {
            if input.contains("\"POST\"") {
                seen.set(seen.get() + 1);
            }
            counter(input, 1, false)
        });
        let first = f.deploy("first");
        assert_eq!(first["status"], "completed", "{first}");
        assert!(first["service"]["rehearsal"]["previous_sha256"].is_null());
        let before = f.release()["current"].clone();
        let second = f.deploy("second");
        assert_eq!(second["status"], "completed", "{second}");
        let summary = &second["service"]["rehearsal"];
        assert_eq!(
            (&summary["writes"], &summary["duplicates"]),
            (&json!(1), &json!(1))
        );
        assert_eq!(summary["edges"], json!([["counter"]]));
        assert_eq!(
            summary["previous_sha256"],
            evidence::hash(before.to_string().as_bytes())
        );
        assert_eq!(writes.get(), 2);
        assert_eq!(f.release()["previous"], before);
        assert!(!f.dir.join("services/app.sqlite").exists());
        f.rollout("start", "service-start");
        let post = json!({"program":"app","op":"request","api":{"method":"POST","path":"/total","key":"orders","body":1}});
        let once = f.call("factory.rollout", "inc", post.clone());
        let again = f.call("factory.rollout", "inc", post);
        assert_eq!(once["output"], json!({"total":1}), "{once}");
        assert_eq!(again["output"], once["output"]);
        assert_eq!(writes.get(), 3);
    }

    #[test]
    fn uos_b03_failed_rehearsal_keeps_the_approved_generation() {
        let f = fixture::Fixture::new(counter_program());
        f.worker(|_, _, input| counter(input, 1, false));
        assert_eq!(f.deploy("first")["status"], "completed");
        assert_eq!(f.rollout("start", "service-start")["status"], "completed");
        let before = f.release();
        let db = f.dir.join("services/app.sqlite");
        for (name, step, lost, reason) in [
            ("double", 2, false, "rehearsal_write_failed"),
            ("blind", 1, true, "rehearsal_readback_failed"),
        ] {
            f.worker(move |_, _, input| counter(input, step, lost));
            let failed = f.deploy(name);
            assert_eq!(failed["reason"], reason, "{failed}");
            assert_eq!(f.release(), before);
            assert_eq!(Store::scratch(&db).unwrap().get("orders").unwrap(), None);
        }
        let spec: Service = serde_json::from_value(counter_program()["service"].clone()).unwrap();
        let probe = spec.rehearsal.as_ref().unwrap();
        let mut calls = 0;
        let drift = rehearse_state(
            &spec,
            probe,
            || {
                calls += 1;
                Ok(format!("g{}", calls / 3))
            },
            |_, req, state| {
                let input = json!({"request":req,"state":state}).to_string();
                spec.reply(req, &counter(&input, 1, false)?)
            },
        );
        assert_eq!(drift.unwrap_err(), "rehearsal_generation_changed");
        let mut bad = counter_program();
        bad["service"]["rehearsal"]["state"] = json!({"total":0});
        let program: Program = serde_json::from_value(bad).unwrap();
        assert!(!program.service.as_ref().unwrap().valid(&program));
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
