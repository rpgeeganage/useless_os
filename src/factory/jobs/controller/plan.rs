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
    let plan = describe(&p.isolation.scope(home), &p, req.deploy)?;
    let mut blockers = vec![];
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
