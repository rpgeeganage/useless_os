//! Durable, controller-owned plans. A caller may narrow the limits but never
//! provide its own stage names, commands or dependencies.
use super::*;

#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct Constraints {
    cpu: Option<u64>,
    memory_mib: Option<u64>,
    disk_mib: Option<u64>,
    pub(super) max_seconds: Option<u64>,
    max_cost_micros: Option<u64>,
}

impl Constraints {
    pub(super) fn check(&self, estimate: &Value) -> Result<(), String> {
        for (key, ceiling) in [
            ("cpu", self.cpu),
            ("memory_mib", self.memory_mib),
            ("disk_mib", self.disk_mib),
            ("seconds", self.max_seconds),
            ("cost_micros", self.max_cost_micros),
        ] {
            if ceiling.is_some_and(|n| estimate[key].as_u64().is_none_or(|v| v > n)) {
                return Err(format!("constraint_exceeded_{key}"));
            }
        }
        Ok(())
    }
}

// A pipeline can itself be named 'api' or 'chain-0-0'. Reserve the existing
// API and integration job IDs, including for retries of saved objectives.
pub(super) fn health_stage(label: &str, pipeline: &str) -> String {
    if pipeline == "api" || pipeline.starts_with("chain-") {
        format!("{label}:health:{pipeline}")
    } else {
        format!("{label}-{pipeline}")
    }
}

pub(super) fn describe(home: &Home, p: &Program, deploy: bool) -> Result<Value, String> {
    let mut steps = vec![];
    let mut prior = Vec::<String>::new();
    let mut estimates = (0u64, 0u64, Some(0u64));
    let mut components = json!({});
    let mut edges = BTreeSet::new();
    let mut add = |id: String, task: &str| {
        steps.push(json!({"id":id,"task":task,"requires":prior}));
        prior = vec![id];
    };
    for k in &p.pipelines {
        let (spec, pin, _) = workflow::definition(home, k)?;
        let controls = spec.requirements();
        let (calls, price) = spec.reservation();
        estimates.0 += controls["timeout_seconds"]
            .as_u64()
            .ok_or("missing_limit")?;
        estimates.1 += calls;
        estimates.2 = estimates
            .2
            .zip(price)
            .map(|(sum, rate)| sum + calls * u64::from(rate));
        components[k] = json!({"workflow_sha256":pin,"build":controls["build"],"planner":controls["planner"],
            "builder":controls["builder"],"reviewers":controls["reviewers"],"editable":spec.editable});
        add(format!("prepare-{k}"), "inspect_source");
        add(format!("verify-{k}"), "plan_implement_test_review_sign");
    }
    if deploy {
        for k in &p.pipelines {
            add(health_stage("accept", k), "health");
        }
        if p.service.is_some() {
            add("accept-api".into(), "service_health");
        }
    }
    for (i, c) in p.integration.iter().enumerate() {
        for (n, k) in c.path.iter().enumerate() {
            add(format!("accept-chain-{i}-{n}"), "integration");
            if n > 0 {
                edges.insert([c.path[n - 1].clone(), k.clone()]);
            }
        }
    }
    if deploy {
        add("publish".into(), "activate_checked_release");
    }
    let limit = serde_json::to_value(&p.limits).map_err(error)?;
    let seconds = limit["timeoutSeconds"].as_u64().unwrap_or(estimates.0);
    let managed = managed::backend(home)? != managed::Backend::Openshell;
    Ok(
        json!({"steps":steps,"components":components,"dependencies":edges,
        "delivery":deploy,"monitor_interval_seconds":if deploy{p.probe_seconds}else{None},
        "estimate":{"cpu":managed.then_some(1),"memory_mib":managed.then_some(512),
            "disk_mib":managed.then_some(128),"seconds":seconds,"calls":estimates.1,
            "cost_micros":estimates.2,"basis":"serial_worker_limits_and_workflow_budgets"}}),
    )
}

pub(super) fn simulate(
    home: &Home,
    bundle: &Bundle,
    dir: &Path,
    name: &str,
    text: &str,
) -> Result<Value, String> {
    let mut info = negotiate(home, bundle, dir, name)?;
    if text.is_empty() {
        return Ok(info);
    }
    let mut raw: Value = serde_json::from_str(text).map_err(|_| "invalid_objective")?;
    let object = raw.as_object_mut().ok_or("invalid_objective")?;
    object.entry("program").or_insert(json!(name));
    let req: RequestData = serde_json::from_value(raw).map_err(|_| "invalid_objective")?;
    if req.program != name {
        return Err("program_changed".into());
    }
    let (p, _) = Program::load(home, name)?;
    req.validate(
        "factory.objective",
        &p,
        info["program_sha256"]
            .as_str()
            .ok_or("program_unavailable")?,
    )?;
    let mut plan = describe(&p.isolation.scope(home), &p, req.deploy)?;
    let mut blockers = vec![];
    match merged_source(&p.isolation.scope(home), bundle, name, &p, &req) {
        Ok(Some((digest, _))) => plan["merged_source"] = json!(digest),
        Ok(None) => (),
        Err(reason) => blockers.push(reason),
    }
    if let Some(limits) = &req.constraints {
        if let Err(reason) = limits.check(&plan["estimate"]) {
            blockers.push(reason);
        }
    }
    if let Err(reason) = p.limits.preview(dir, name, &plan["estimate"]) {
        blockers.push(reason);
    }
    if req.deploy && info["delivery"] != true {
        blockers.push("delivery_unavailable".into());
    }
    if req.deploy && info["storage_ready"] != true {
        blockers.push("service_database_unavailable".into());
    }
    for k in &p.pipelines {
        if info["pipelines"][k]["files_required"] == true
            && req.files.get(k).is_none_or(|v| v.is_empty())
        {
            blockers.push(format!("{k}:files_required"));
        }
    }
    if !blockers.is_empty() {
        info["ready"] = json!(false);
        info["blocked"]
            .as_array_mut()
            .ok_or("invalid_plan")?
            .extend(blockers.into_iter().map(Value::String));
    }
    info["consumers"] = lifecycle::impact(home, &p)?;
    info["plan"] = plan;
    info["simulation"] = json!(true);
    Ok(info)
}

/// Opt-in guard for rollouts derived from an independently observed merge.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct MergeGuard {
    repo_id: u64,
    max_age_seconds: u64,
}

/// Written by the operator. Callers cannot supply this record.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MergedSource {
    state: String,
    repo_id: u64,
    change: u64,
    method: String,
    proposed: String,
    revision: String,
    archive_sha256: String,
    observed_ms: u64,
    receipt: String,
    approval: Option<Approval>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Approval {
    program: String,
    environment: String,
    isolation: Isolation,
    archive_sha256: String,
}

impl MergeGuard {
    pub(super) fn valid(&self, p: &Program) -> bool {
        self.repo_id > 0
            && (1..=604_800).contains(&self.max_age_seconds)
            && p.pipelines.len() == 1
            && !p.health.is_empty()
            && !p.continuous
            && p.repair.is_none()
            && p.maintenance.iter().all(|m| !m.deploy)
    }
}

fn operator_file(home: &Home, relative: &str) -> Result<Vec<u8>, String> {
    let path = paths::confined_join(&home.root, Path::new(relative))?;
    let meta = fs::symlink_metadata(path).map_err(|_| "merge_evidence_missing")?;
    #[cfg(unix)]
    let shared = std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o022 != 0;
    #[cfg(not(unix))]
    let shared = false;
    if !meta.is_file() || shared {
        return Err("merge_evidence_untrusted".into());
    }
    workflow::device_file(home, relative, 64 * 1024)
}

/// Check the observed merge and its own signed verdict. Returns the record digest and source bytes.
pub(super) fn merged_source(
    home: &Home,
    bundle: &Bundle,
    name: &str,
    p: &Program,
    req: &RequestData,
) -> Result<Option<(String, String)>, String> {
    if !req.deploy || p.merged_source.is_none() {
        return Ok(None);
    }
    if !req.files.values().all(BTreeMap::is_empty) {
        return Err("merged_source_edited".into());
    }
    observed_merge(home, bundle, name, p)
}

fn observed_merge(
    home: &Home,
    bundle: &Bundle,
    name: &str,
    p: &Program,
) -> Result<Option<(String, String)>, String> {
    let Some(guard) = p.merged_source.as_ref() else {
        return Ok(None);
    };
    let raw = operator_file(home, &format!("factory/merges/{name}.json"))?;
    let m: MergedSource = serde_json::from_slice(&raw).map_err(|_| "invalid_merge_record")?;
    if m.state != "merged" {
        return Err("unmerged_change".into());
    }
    let (spec, _, _) = workflow::definition(home, &p.pipelines[0])?;
    let age = now().checked_sub(m.observed_ms).ok_or("stale_merge")?;
    if age > guard.max_age_seconds * 1000 {
        return Err("stale_merge".into());
    }
    if m.repo_id != guard.repo_id
        || m.change == 0
        || !matches!(m.method.as_str(), "merge" | "squash" | "rebase")
        || m.proposed.len() != 40
        || !m.proposed.bytes().all(|c| c.is_ascii_hexdigit())
        || m.revision.eq_ignore_ascii_case(&m.proposed)
        || m.revision != spec.source.revision
        || spec.source.archive_sha256.as_deref() != Some(m.archive_sha256.as_str())
    {
        return Err("merged_source_mismatch".into());
    }
    let approval = m.approval.as_ref().ok_or("target_approval_required")?;
    if approval.program != name
        || approval.environment != p.environment
        || approval.isolation != p.isolation
        || approval.archive_sha256 != m.archive_sha256
    {
        return Err("target_approval_required".into());
    }
    name_of(Some(&m.receipt))?;
    let envelope: Value = serde_json::from_slice(&operator_file(
        home,
        &format!("factory/verification/receipts/{}.json", m.receipt),
    )?)
    .map_err(|_| "merge_verdict_invalid")?;
    let payload = envelope["payload"]
        .as_str()
        .ok_or("merge_verdict_invalid")?;
    let key = evidence::key(home, false)?.verifying_key();
    let signature = envelope["signature"]
        .as_str()
        .and_then(|s| hex::decode(s).ok())
        .and_then(|b| ed25519_dalek::Signature::from_slice(&b).ok())
        .ok_or("merge_verdict_invalid")?;
    key.verify_strict(payload.as_bytes(), &signature)
        .map_err(|_| "merge_verdict_invalid")?;
    let r: Value = serde_json::from_str(payload).map_err(|_| "merge_verdict_invalid")?;
    if r["kind"] != "useless.os/verification/v1"
        || r["job"] != m.receipt.as_str()
        || r["verdict"] != "pass"
        || r["cleanup"] != "clear"
        || r["policy"] != bundle.policy_hash.as_str()
        || r["requested_engine"] != json!(p.isolation)
        || r["observed_engine"] != r["requested_engine"]
        || r["completed"].as_u64().unwrap_or(0) == 0
        || r["repo_id"] != m.repo_id
        || r["change"] != m.change
        || r["head_revision"] != m.revision.as_str()
        || r["head_archive"] != m.archive_sha256.as_str()
    {
        return Err("merge_verdict_mismatch".into());
    }
    Ok(Some((evidence::hash(&raw), m.archive_sha256)))
}

/// Report each merge prerequisite separately without changing state.
pub(super) fn merge_states(home: &Home, bundle: &Bundle, name: &str, p: &Program) -> Value {
    let Some(guard) = p.merged_source.as_ref() else {
        return json!({"observed_merge":"not_configured","merged_bytes":"not_configured",
            "revision_verified":"not_configured","rollout_authorized":"not_configured"});
    };
    let record = operator_file(home, &format!("factory/merges/{name}.json"))
        .ok()
        .and_then(|raw| serde_json::from_slice::<MergedSource>(&raw).ok());
    let Some(m) = record else {
        return json!({"observed_merge":"missing","merged_bytes":"missing",
            "revision_verified":"missing","rollout_authorized":"missing"});
    };
    let fresh = now()
        .checked_sub(m.observed_ms)
        .is_some_and(|age| age <= guard.max_age_seconds * 1000);
    let observed = m.state == "merged" && m.repo_id == guard.repo_id && m.change > 0;
    let bytes = workflow::definition(home, &p.pipelines[0]).is_ok_and(|(spec, _, _)| {
        m.revision == spec.source.revision
            && spec.source.archive_sha256.as_deref() == Some(m.archive_sha256.as_str())
    });
    let authorized = m.approval.as_ref().is_some_and(|a| {
        a.program == name
            && a.environment == p.environment
            && a.isolation == p.isolation
            && a.archive_sha256 == m.archive_sha256
    });
    let verified = match observed_merge(home, bundle, name, p) {
        Ok(Some(_)) => "verified",
        Err(e) if e.starts_with("merge_verdict") => "invalid",
        Err(e) if e == "merge_evidence_missing" => "missing",
        _ => "unchecked",
    };
    let flag = |ok: bool| if ok { "present" } else { "mismatch" };
    json!({
        "observed_merge": if !observed { "missing" } else if fresh { "present" } else { "expired" },
        "merged_bytes": flag(bytes),
        "revision_verified": verified,
        "rollout_authorized": if m.approval.is_none() { "missing" } else { flag(authorized) },
        "revision": m.revision,
        "archive_sha256": m.archive_sha256,
    })
}

/// The signed deployable change must come from exactly the merged bytes.
pub(super) fn merged_change(op: &Operation<'_>, pinned: &Value, set: &Value) -> Result<(), String> {
    let (spec_name, p) = (op.request.program.as_str(), &op.program);
    let Some((digest, archive)) = observed_merge(op.home, op.bundle, spec_name, p)? else {
        return Ok(());
    };
    if *pinned != digest.as_str() {
        return Err("merge_record_changed".into());
    }
    let pipeline = &p.pipelines[0];
    let id = set[pipeline].as_str().ok_or("verified_job_required")?;
    let job = Job::inspect(&file(op.dir, "jobs", id)?)?;
    let artifact = evidence::verified(op.home, &job)?;
    evidence::check_publication(op.home, op.bundle, &artifact)?;
    let (_, workflow_pin, _) = workflow::definition(op.home, pipeline)?;
    if job.report["source_sha256"] != archive.as_str()
        || job.report["workflow_sha256"] != workflow_pin.as_str()
    {
        return Err("merged_source_mismatch".into());
    }
    Ok(())
}

impl Operation<'_> {
    pub(super) fn check_dependencies(&self, stage: &str) -> Result<(), String> {
        let Some(steps) = self.state["plan"]["steps"].as_array() else {
            return Ok(());
        };
        let step = steps
            .iter()
            .find(|v| v["id"] == stage)
            .ok_or("stage_not_in_plan")?;
        for need in step["requires"].as_array().ok_or("invalid_plan")? {
            if self.state["timeline"][need.as_str().ok_or("invalid_plan")?]["status"] != "completed"
            {
                return Err("dependency_incomplete".into());
            }
        }
        Ok(())
    }
}

// The commit lease serializes cancellation with the last release check. Once
// published, an old operation may report its result but cannot be cancelled.
pub(in crate::factory::jobs) fn cancel(
    home: &Home,
    bundle: &Bundle,
    dir: &Path,
    name: &str,
) -> Result<Value, String> {
    for action in ["factory.objective", "factory.progress", "factory.cancel"] {
        guard(home, bundle, action)?;
    }
    let path = file(dir, "operations", name)?;
    let _finish = lease(&path.with_extension("commit"))?.ok_or("factory_busy")?;
    let mut state = read(&path)?;
    if state["action"] != "factory.objective" {
        return Err("objective_not_found".into());
    }
    if !state["finished_ms"].is_null() {
        return Ok(project(&state));
    }
    let program = state["program"].as_str().ok_or("invalid_program")?;
    if read(&file(dir, "releases", program)?)?["last_operation"] == name {
        return Err("already_published".into());
    }
    save(&path.with_extension("cancel"), &json!(true))?;
    let settled = cancel_children(home, bundle, dir, &state)?;
    drop(_finish);
    if settled && !state["next_ms"].is_null() {
        return dispatch(home, bundle, dir, name, None, false);
    }
    state["status"] = json!("cancellation_requested");
    Ok(project(&state))
}

pub(super) fn cancel_children(
    home: &Home,
    bundle: &Bundle,
    dir: &Path,
    v: &Value,
) -> Result<bool, String> {
    let mut settled = true;
    for step in v["timeline"]
        .as_object()
        .into_iter()
        .flat_map(|m| m.values())
    {
        let Some(id) = step["job"].as_str() else {
            continue;
        };
        let path = file(dir, "jobs", id)?;
        if !path.try_exists().map_err(error)? {
            continue;
        }
        let mut job = Job::inspect(&path)?;
        if job.active() || matches!(job.report["cleanup"].as_str(), Some("pending" | "unknown")) {
            guard(home, bundle, "factory.cancel")?;
            job.cancel(home, bundle, dir)?;
            settled &= !job.active() && job.report["cleanup"] == "clear";
        }
    }
    Ok(settled)
}

// Wait on the authenticated caller's own journal. A new connection can
// retrieve the same terminal event by name after a transport interruption.
pub(super) fn notification(
    home: &Home,
    bundle: &Bundle,
    dir: &Path,
    name: &str,
    text: &str,
) -> Result<Value, String> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Watch {
        wait_seconds: u64,
    }
    let Watch { wait_seconds } = serde_json::from_str(text).map_err(|_| "invalid_wait")?;
    if wait_seconds > 20 {
        return Err("invalid_wait".into());
    }
    let path = file(dir, "operations", name)?;
    let deadline = Instant::now() + Duration::from_secs(wait_seconds);
    loop {
        guard(home, bundle, "factory.progress")?;
        let v = read(&path)?;
        if v["name"] != name {
            return Err("operation_not_found".into());
        }
        let event = match v["status"].as_str() {
            Some("failed") if v["next_action"].is_string() => "intervention",
            Some("completed") => "completed",
            Some("failed") => "failed",
            Some("cancelled") => "cancelled",
            Some("queued" | "waiting" | "running") => "pending",
            _ => return Err("invalid_operation_state".into()),
        };
        if event != "pending" || Instant::now() >= deadline || caller::deadline_expired() {
            return Ok(
                json!({"name":name,"program":v["program"],"event":event,"status":v["status"],
                "finished_ms":v["finished_ms"],"next_action":v["next_action"],"reason":v["reason"]}),
            );
        }
        thread::sleep(Duration::from_millis(250));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn probe_stages_are_distinct_from_pipeline_names() {
        assert_ne!(health_stage("accept", "api"), "accept-api");
        assert_ne!(health_stage("accept", "chain-0-0"), "accept-chain-0-0");
        assert_eq!(health_stage("accept", "worker"), "accept-worker");
    }

    #[test]
    fn estimates_refuse_unknown_prices_and_insufficient_limits() {
        let c: Constraints =
            serde_json::from_value(json!({"disk_mib":128,"max_cost_micros":9})).unwrap();
        assert!(c.check(&json!({"disk_mib":128,"cost_micros":9})).is_ok());
        for e in [
            json!({"disk_mib":128}),
            json!({"disk_mib":129,"cost_micros":1}),
            json!({"disk_mib":128,"cost_micros":10}),
        ] {
            assert!(c.check(&e).is_err());
        }
    }
}

#[cfg(test)]
mod merge_tests {
    use super::*;
    use fixture::Fixture;

    fn program() -> Value {
        json!({"pipelines":["web"],"isolation":"container","environment":"staging",
            "health":{"web":{"input":"ok","expect":"ok"}},
            "mergedSource":{"repoId":7,"maxAgeSeconds":600}})
    }

    fn objective() -> Value {
        json!({"program":"app","goal":"change","deploy":true})
    }

    fn record() -> Value {
        json!({"state":"merged","repo_id":7,"change":42,"method":"squash","proposed":"e".repeat(40),
            "revision":"a".repeat(40),"archive_sha256":"b".repeat(64),"observed_ms":now(),"receipt":"post-merge",
            "approval":{"program":"app","environment":"staging","isolation":"container","archive_sha256":"b".repeat(64)}})
    }

    fn put(f: &Fixture, path: &str, value: &Value) {
        save(&f.home.root.join(path), value).unwrap();
    }

    fn receipt(f: &Fixture, name: &str, revision: &str, archive: &str) {
        let payload =
            json!({"kind":"useless.os/verification/v1","job":name,"attempt":"1".repeat(64),
            "repo_id":7,"change":42,"base_revision":"f".repeat(40),"base_archive":"0".repeat(64),
            "head_revision":revision,"head_archive":archive,"suite":"suite","version":"1",
            "policy":f.bundle.policy_hash,"dependency":"2".repeat(64),"runtime":"3".repeat(64),
            "requested_engine":"container","observed_engine":"container","attempt_number":1,
            "verdict":"pass","cleanup":"clear","completed":2})
            .to_string();
        let (signature, public_key) = evidence::sign_payload(&f.home, &payload).unwrap();
        put(
            f,
            &format!("factory/verification/receipts/{name}.json"),
            &json!({"payload":payload,"signature":signature,"public_key":public_key}),
        );
    }

    fn try_deploy(f: &Fixture, name: &str, body: Value) -> Result<Value, String> {
        execute(
            &f.home,
            &f.bundle,
            &f.dir,
            "factory.objective",
            Some(name),
            &body.to_string(),
        )
    }

    fn refused(f: &Fixture, value: Value, reason: &str) {
        put(f, "factory/merges/app.json", &value);
        let preview = f.call("factory.negotiate", "app", objective());
        assert_eq!(preview["ready"], false);
        assert!(
            preview["blocked"]
                .as_array()
                .unwrap()
                .contains(&json!(reason)),
            "{preview}"
        );
        assert_eq!(try_deploy(f, "blocked", objective()).unwrap_err(), reason);
        assert!(!file(&f.dir, "releases", "app").unwrap().exists());
    }

    #[test]
    fn uos_b05_matching_merge_plans_and_activates_the_signed_change() {
        for method in ["merge", "squash", "rebase"] {
            let f = Fixture::new(program());
            receipt(&f, "post-merge", &"a".repeat(40), &"b".repeat(64));
            let mut m = record();
            m["method"] = json!(method);
            put(&f, "factory/merges/app.json", &m);
            let preview = f.call("factory.negotiate", "app", objective());
            let pin = preview["plan"]["merged_source"].clone();
            assert!(pin.is_string(), "{preview}");
            let mut local = program();
            local.as_object_mut().unwrap().remove("mergedSource");
            let baseline = Fixture::new(local).call("factory.negotiate", "app", objective());
            assert_eq!(preview["blocked"], baseline["blocked"], "{preview}");
            assert!(baseline["plan"].get("merged_source").is_none());
            f.worker(|_, _, input| Ok(input.to_owned()));
            let done = f.deploy("merged");
            assert_eq!(done["status"], "completed", "{done}");
            let change = f.release()["current"]["web"].as_str().unwrap().to_owned();
            let job = Job::inspect(&file(&f.dir, "jobs", &change).unwrap()).unwrap();
            assert_eq!(job.report["source_sha256"], "b".repeat(64));
            assert!(evidence::verified(&f.home, &job).is_ok());
            assert_eq!(f.deploy("merged")["status"], "completed");
            assert_eq!(f.release()["current"]["web"], change.as_str());
        }
    }

    #[test]
    fn uos_b05_mismatched_source_receipt_or_approval_blocks() {
        let f = Fixture::new(program());
        receipt(&f, "post-merge", &"a".repeat(40), &"b".repeat(64));
        receipt(&f, "before", &"e".repeat(40), &"c".repeat(64));
        for (field, value, reason) in [
            (
                "archive_sha256",
                json!("c".repeat(64)),
                "merged_source_mismatch",
            ),
            ("receipt", json!("before"), "merge_verdict_mismatch"),
            ("approval", Value::Null, "target_approval_required"),
            ("state", json!("proposed"), "unmerged_change"),
            ("proposed", json!("a".repeat(40)), "merged_source_mismatch"),
            ("observed_ms", json!(0), "stale_merge"),
        ] {
            let mut m = record();
            m[field] = value;
            refused(&f, m, reason);
        }
        let mut other = record();
        other["approval"]["environment"] = json!("production");
        refused(&f, other, "target_approval_required");
        let mut edited = objective();
        edited["files"] = json!({"web":{"worker.py":"x"}});
        put(&f, "factory/merges/app.json", &record());
        assert_eq!(
            try_deploy(&f, "edited", edited).unwrap_err(),
            "merged_source_edited"
        );
        assert_eq!(fs::read_dir(f.dir.join("jobs")).unwrap().count(), 0);
    }

    #[test]
    fn uos_b05_receipt_alone_or_withdrawn_merge_never_activates() {
        let f = Fixture::new(program());
        receipt(&f, "post-merge", &"a".repeat(40), &"b".repeat(64));
        assert_eq!(
            try_deploy(&f, "alone", objective()).unwrap_err(),
            "merge_evidence_missing"
        );
        let promoted = f.call(
            "factory.objective",
            "alone",
            json!({"program":"app","goal":"x"}),
        );
        assert_eq!(promoted["status"], "completed", "{promoted}");
        assert!(!file(&f.dir, "releases", "app").unwrap().exists());

        let path = f.home.root.join("factory/merges/app.json");
        put(&f, "factory/merges/app.json", &record());
        f.worker(move |_, _, input| {
            let _ = fs::remove_file(&path);
            Ok(input.to_owned())
        });
        let withdrawn = f.deploy("withdrawn");
        assert_eq!(withdrawn["reason"], "merge_evidence_missing", "{withdrawn}");
        assert!(!file(&f.dir, "releases", "app").unwrap().exists());
    }
}
