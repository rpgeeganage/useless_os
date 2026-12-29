//! Caller-scoped operations. Only device programs define sources, tests,
//! maintenance, isolation and rollout gates. No agent-supplied commands.
mod automation;
mod budget;
mod canary;
pub(super) mod continuity;
mod incidents;
mod lifecycle;
mod plan;
mod portable;
pub use portable::Package;
mod service;
use super::*;
use crate::factory::Isolation;
pub(in crate::factory) use budget::snapshot_cap;
use std::collections::{BTreeMap, BTreeSet};
type Files = BTreeMap<String, managed::workspace::Changes>;

/// On a fixture thread, briefly wait out leases inherited by concurrent test forks.
#[cfg(test)]
fn lease(path: &Path) -> Result<Option<fs::File>, String> {
    fixture::lease(path)
}

pub(super) const ACTIONS: &[&str] = &[
    "factory.negotiate",
    "factory.objective",
    "factory.progress",
    "factory.rollout",
    "factory.memory",
    "factory.schedule",
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Probe {
    input: String,
    expect: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Chain {
    path: Vec<String>,
    input: String,
    expect: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Maintenance {
    kind: String,
    slot: Option<u8>,
    #[serde(default)]
    run: Option<Probe>,
    #[serde(default)]
    goal: String,
    #[serde(default)]
    files: Files,
    #[serde(default)]
    deploy: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Program {
    #[serde(default = "development")]
    environment: String,
    pipelines: Vec<String>,
    isolation: Isolation,
    #[serde(default)]
    health: BTreeMap<String, Probe>,
    #[serde(default)]
    integration: Vec<Chain>,
    #[serde(default)]
    rollout: Vec<u64>,
    #[serde(default)]
    limits: budget::Limits,
    canary: Option<canary::Gate>,
    repair: Option<incidents::Repair>,
    #[serde(default)]
    escalate: bool,
    service: Option<service::Service>,
    merged_source: Option<plan::MergeGuard>,
    probe_seconds: Option<u64>,
    interval_seconds: Option<u64>,
    #[serde(default)]
    maintenance: Vec<Maintenance>,
    #[serde(default)]
    continuous: bool,
    #[serde(default)]
    reconcile_upstream: bool,
    #[serde(default)]
    approved_history: BTreeMap<String, Vec<String>>,
}

fn development() -> String {
    "development".into()
}
impl Program {
    fn load(home: &Home, name: &str) -> Result<(Self, String), String> {
        name_of(Some(name))?;
        let raw = workflow::device_file(home, &format!("factory/programs/{name}.json"), 65536)?;
        let p: Self = serde_json::from_slice(&raw).map_err(|_| "invalid_program")?;
        let members = p.pipelines.iter().collect::<BTreeSet<_>>();
        if !matches!(
            p.environment.as_str(),
            "development" | "testing" | "staging" | "production"
        ) || p.reconcile_upstream && !p.continuous
            || p.service.as_ref().is_some_and(|s| !s.valid(&p))
            || p.merged_source.as_ref().is_some_and(|g| !g.valid(&p))
            || p.repair.as_ref().is_some_and(|v| {
                p.probe_seconds.is_none()
                    || v.goal.trim().is_empty()
                    || v.goal.len() > 3900
                    || v.files.keys().any(|k| !members.contains(k))
            })
            || !p.limits.valid()
            || !(1..=4).contains(&members.len())
            || members.len() != p.pipelines.len()
            || members.iter().any(|n| name_of(Some(n)).is_err())
            || (!p.health.is_empty() && p.health.keys().collect::<BTreeSet<_>>() != members)
            || p.health
                .values()
                .any(|v| v.input.len() > 8192 || v.expect.len() > 8192)
            || p.integration.len() > 4
            || p.integration.iter().any(|v| {
                !(2..=4).contains(&v.path.len())
                    || v.input.len() > 8192
                    || v.expect.len() > 8192
                    || v.path.iter().any(|k| !members.contains(k))
            })
            || p.approved_history.iter().any(|(k, v)| {
                !members.contains(k)
                    || v.len() > 8
                    || v.iter().any(|h| {
                        h.len() != 64
                            || !h
                                .bytes()
                                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                    })
            })
            || p.canary
                .as_ref()
                .is_some_and(|g| !g.valid() || p.rollout.len() < 2 || p.probe_seconds.is_none())
            || p.rollout.len() > 8
            || (!p.rollout.is_empty()
                && (p.rollout.last() != Some(&100)
                    || p.rollout[0] == 0
                    || p.rollout.windows(2).any(|w| w[0] >= w[1])))
            || p.probe_seconds
                .is_some_and(|v| p.health.is_empty() || !(30..=604800).contains(&v))
            || p.interval_seconds
                .is_some_and(|v| !(60..=2592000).contains(&v))
            || p.maintenance.is_empty() != p.interval_seconds.is_none()
            || p.maintenance.len() > 12
            || p.maintenance.iter().any(|m| {
                if m.kind == "recovery" {
                    return !p
                        .service
                        .as_ref()
                        .is_some_and(|spec| spec.valid_slot(m.slot))
                        || m.deploy
                        || !m.goal.is_empty()
                        || !m.files.is_empty()
                        || m.run.is_some();
                }
                if m.slot.is_some() {
                    return true;
                }
                if m.kind == "prune" {
                    return p.limits.snapshot_retention_days.is_none()
                        || m.deploy
                        || !m.goal.is_empty()
                        || !m.files.is_empty()
                        || m.run.is_some();
                }
                if m.kind == "invoke" {
                    return p.pipelines.len() != 1
                        || p.health.is_empty()
                        || m.deploy
                        || !m.goal.is_empty()
                        || !m.files.is_empty()
                        || m.run
                            .as_ref()
                            .is_none_or(|r| r.input.len() > 8192 || r.expect.len() > 8192);
                }
                m.run.is_some()
                    || !matches!(
                        m.kind.as_str(),
                        "upgrade" | "regression" | "cleanup" | "dependencies"
                    )
                    || (m.kind == "dependencies"
                        && (!p.continuous
                            || p.pipelines.len() != 1
                            || p.health.is_empty()
                            || m.files.len() != 1
                            || !m
                                .files
                                .values()
                                .all(|f| !f.is_empty() && f.values().all(Option::is_some))))
                    || m.goal.trim().is_empty()
                    || m.goal.len() > 4096
                    || m.files.keys().any(|v| !members.contains(v))
                    || m.deploy && p.health.is_empty()
            })
        {
            return Err("invalid_program".into());
        }
        Ok((p, evidence::hash(&raw)))
    }
    fn identity(&self, home: &Home, digest: &str) -> Result<String, String> {
        let mut pins = vec![digest.to_owned(), managed::profile(home)?.1];
        for p in &self.pipelines {
            pins.push(workflow::definition(home, p)?.1);
        }
        Ok(evidence::hash(pins.join(":").as_bytes()))
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RequestData {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    constraints: Option<plan::Constraints>,
    program: String,
    program_sha256: Option<String>,
    isolation: Option<Isolation>,
    #[serde(default)]
    goal: String,
    #[serde(default)]
    deploy: bool,
    #[serde(default)]
    files: Files,
    op: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    api: Option<service::Request>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    backup: Option<service::Backup>,
    pipeline: Option<String>,
    input: Option<String>,
    expect: Option<String>,
}

impl RequestData {
    fn validate(&self, action: &str, p: &Program, pin: &str) -> Result<(), String> {
        if self.isolation.is_some_and(|s| s != p.isolation) {
            return Err("isolation_mismatch".into());
        }
        if self.program_sha256.as_ref().is_some_and(|v| v != pin) {
            return Err("program_changed".into());
        }
        if self.backup.is_some()
            != matches!(
                self.op.as_deref(),
                Some("service-backup" | "service-verify" | "service-restore")
            )
        {
            return Err("invalid_backup_request".into());
        }
        if self.api.is_some() != (self.op.as_deref() == Some("request")) {
            return Err("invalid_service_request".into());
        }
        if action == "factory.objective" {
            if self.op.is_some()
                || self.pipeline.is_some()
                || self.input.is_some()
                || self.expect.is_some()
                || self.goal.trim().is_empty()
                || self.goal.len() > 4096
                || self.files.keys().any(|k| !p.pipelines.contains(k))
            {
                return Err("invalid_objective".into());
            }
        } else {
            if self.constraints.is_some()
                || !self.goal.is_empty()
                || self.deploy
                || !self.files.is_empty()
            {
                return Err("invalid_rollout".into());
            }
            match self.op.as_deref() {
                Some("invoke")
                    if self
                        .pipeline
                        .as_ref()
                        .is_some_and(|k| p.pipelines.contains(k))
                        && self.input.as_ref().is_some_and(|s| s.len() <= 8192)
                        && self.expect.as_ref().is_none_or(|v| v.len() <= 8192) => {}
                Some(
                    "request" | "service-start" | "service-status" | "service-stop"
                    | "service-backup" | "service-verify" | "service-restore",
                ) if p.service.is_some()
                    && self.pipeline.is_none()
                    && self.input.is_none()
                    && self.expect.is_none() => {}
                Some("advance" | "check" | "rollback")
                    if self.pipeline.is_none() && self.input.is_none() && self.expect.is_none() => {
                }
                _ => return Err("invalid_rollout".into()),
            }
        }
        if (self.deploy || self.op.is_some()) && p.health.is_empty() {
            return Err("health_policy_required".into());
        }
        Ok(())
    }
}

pub(super) fn authorize_reconciliation(
    home: &Home,
    dir: &Path,
    program: &str,
    pipeline: &str,
    job: &Job,
    isolation: Isolation,
) -> Result<(), String> {
    let (p, _) = Program::load(home, program)?;
    let release = read(&file(dir, "releases", program)?)?;
    let pin = job.report["workflow_sha256"]
        .as_str()
        .ok_or("missing_digest")?;
    if !p.reconcile_upstream
        || p.isolation != isolation
        || release["current"][pipeline] != job.report["name"]
        || !p
            .approved_history
            .get(pipeline)
            .is_some_and(|v| v.iter().any(|s| s == pin))
    {
        return Err("upstream_approval_required".into());
    }
    Ok(())
}

pub(super) fn authorize_replay(
    home: &Home,
    program: &str,
    pipeline: &str,
    workflow: &str,
    isolation: Isolation,
) -> Result<(), String> {
    let (p, _) = Program::load(home, program)?;
    // An integration-only proposal runs the pinned chain without publishing.
    // Only delivery programs can authorize replay of a historical workflow.
    let delivery = p.health.contains_key(pipeline);
    let integration = p
        .integration
        .iter()
        .any(|chain| chain.path.iter().any(|member| member == pipeline));
    if p.isolation != isolation || !(delivery || integration) {
        return Err("program_changed".into());
    }
    let (_, current, _) = workflow::definition(home, pipeline)?;
    if !delivery && workflow != current {
        return Err("workflow_changed".into());
    }
    if workflow != current
        && !p
            .approved_history
            .get(pipeline)
            .is_some_and(|v| v.iter().any(|s| s == workflow))
    {
        return Err("workflow_changed".into());
    }
    Ok(())
}

pub(super) fn guard(home: &Home, bundle: &Bundle, tool: &str) -> Result<(), String> {
    if !bundle.policy.allows(tool) {
        return Err(format!("policy_denied: {tool}"));
    }
    if caller::current_caller().is_some_and(|id| !crate::auth::active_enrollment(home, &id)) {
        return Err("caller_revoked".into());
    }
    crate::capacity::allows(home, tool)
}

fn file(dir: &Path, section: &str, name: &str) -> Result<PathBuf, String> {
    name_of(Some(name))?;
    paths::confined_join(dir, Path::new(&format!("{section}/{name}.json")))
}
fn save(path: &Path, data: &Value) -> Result<(), String> {
    crate::state::write_private(path, &data.to_string()).map_err(error)
}
fn read(path: &Path) -> Result<Value, String> {
    if !path.try_exists().map_err(error)? {
        return Ok(Value::Null);
    }
    serde_json::from_slice(&fs::read(path).map_err(error)?)
        .map_err(|_| "invalid_operation_state".into())
}
fn records(dir: &Path, section: &str) -> Result<Vec<String>, String> {
    let folder = paths::confined_join(dir, Path::new(section))?;
    if !folder.try_exists().map_err(error)? {
        return Ok(vec![]);
    }
    let mut names = vec![];
    for entry in fs::read_dir(&folder).map_err(error)? {
        let path = entry.map_err(error)?.path();
        if path.extension().is_some_and(|v| v == "json") {
            if let Ok(name) = name_of(path.file_stem().and_then(|v| v.to_str())) {
                names.push(name.to_string());
            }
        }
    }
    Ok(names)
}

pub(super) fn memory(dir: &Path, pipeline: &str) -> Result<Value, String> {
    let list = read(&file(dir, "memory", pipeline)?)?;
    if list.is_array() {
        Ok(list)
    } else {
        Ok(json!([]))
    }
}
fn remember(dir: &Path, pipeline: &str, mut item: Value) -> Result<Value, String> {
    let path = file(dir, "memory", pipeline)?;
    let lock = lease(&path.with_extension("lock"))?.ok_or("factory_busy")?;
    let mut list = memory(dir, pipeline)?;
    let items = list.as_array_mut().ok_or("invalid_memory")?;
    if item["job"].is_null() || !items.iter().any(|v| v["job"] == item["job"]) {
        item["at_ms"] = json!(now());
        items.insert(0, item);
        items.truncate(8);
        save(&path, &list)?;
    }
    // A concurrent fork can briefly retain an inherited file description.
    // Release the lock explicitly before a subsequent memory update.
    lock.unlock().map_err(error)?;
    Ok(list)
}

pub(super) fn intake(
    home: &Home,
    bundle: &Bundle,
    plan: &Value,
    isolation: Isolation,
) -> Result<Value, String> {
    let mut matches = vec![];
    if guard(home, bundle, "factory.negotiate").is_ok() && plan["ready"] == true {
        let root = paths::confined_join(&home.root, Path::new("factory"))?;
        let mut names = records(&root, "programs")?;
        names.sort();
        for name in names.into_iter().take(128) {
            let Ok((p, digest)) = Program::load(home, &name) else {
                continue;
            };
            if p.isolation != isolation || p.pipelines.len() != 1 {
                continue;
            }
            let key = &p.pipelines[0];
            let Ok((spec, _, _)) = workflow::definition(home, key) else {
                continue;
            };
            if spec.source.archive_sha256.is_some() && json!(spec.source) == plan["source"] {
                if let Ok(pin) = p.identity(home, &digest) {
                    matches.push(json!({"program":name,"pipeline":key,"program_sha256":pin,"isolation":isolation}));
                }
            }
            if matches.len() == 12 {
                break;
            }
        }
    }
    let next = if !matches.is_empty() {
        "factory.negotiate"
    } else if plan["ready"] == true {
        "request_owner_recipe"
    } else if plan["builder"].is_null() && plan["detected"].as_array().is_some_and(|v| v.len() > 1)
    {
        "choose_builder"
    } else if plan["projects"].as_array().is_some_and(|v| !v.is_empty()) {
        "select_subdir"
    } else if plan["missing_files"]
        .as_array()
        .is_some_and(|v| !v.is_empty())
    {
        "adapt_worker"
    } else {
        "resolve_blockers"
    };
    Ok(
        json!({"matches":matches,"next":next,"approval_required":matches.is_empty(),"isolation":isolation,
        "recipe_draft":plan.get("source").map(|source|json!({"source":source,"template":plan["adaptation"]["template"],"holdouts":[]})),
        "template_draft":plan["pipeline"].get("spec").map(|spec|json!({"editable":spec["editable"],"pinnedFiles":spec["pinnedFiles"]})),
        "program_draft":plan.get("source").map(|_|json!({"isolation":isolation,"pipelines":["project"],"continuous":true})),
        "requires":["owner_template","independent_holdouts","approved_program"]}),
    )
}

pub(super) fn negotiate(
    original: &Home,
    bundle: &Bundle,
    dir: &Path,
    name: &str,
) -> Result<Value, String> {
    let (p, digest) = Program::load(original, name)?;
    let home = &p.isolation.scope(original);
    let mut blocked = vec![];
    if let Err(e) = p.limits.check(home) {
        blocked.push(e);
    }
    let lifecycle = lifecycle::state(dir, name)?;
    if lifecycle != "enabled" {
        blocked.push("application_inactive".into());
    }
    let mut operation_blocked = blocked.clone();
    if p.health.is_empty() {
        operation_blocked.push("health_policy_required".into());
    }
    for t in [
        "factory.progress",
        "factory.rollout",
        "factory.artifacts",
        "factory.status",
        "factory.build",
        "factory.run",
        "sandbox.create",
        "sandbox.remove",
    ] {
        if guard(original, bundle, t)
            .and_then(|_| guard(home, bundle, t))
            .is_err()
        {
            operation_blocked.push(t.to_owned());
        }
    }
    let mut requirements = json!({});
    for t in [
        "factory.objective",
        "factory.progress",
        "factory.prepare",
        "factory.execute",
        "factory.status",
        "factory.artifacts",
        "sandbox.create",
        "sandbox.remove",
        "factory.build",
        "factory.test",
        "factory.run",
    ] {
        if guard(original, bundle, t)
            .and_then(|_| guard(home, bundle, t))
            .is_err()
        {
            blocked.push(t.to_owned());
        }
    }
    for k in &p.pipelines {
        match workflow::definition(home, k) {
            Ok((spec, pin, recipe)) => {
                let mut controls = spec.requirements();
                controls["workflow_sha256"] = json!(pin);
                if !p.integration.is_empty() && guard(home, bundle, "factory.rollout").is_err() {
                    blocked.push(format!("{k}: integration_requires_rollout"));
                }
                controls["pending_activation"] = json!(recipe && !recipes::active(home, k, &pin));
                if let Err(reason) = managed::validate_job(home, bundle, Some(&spec.source)) {
                    blocked.push(format!("{k}: {reason}"));
                }
                if controls["builder"] != true || integrations::check_agents(home, bundle).is_err()
                {
                    controls["files_required"] = json!(true);
                }
                if (controls["planner"] == true || controls["reviewers"] != 0)
                    && integrations::check_agents(home, bundle).is_err()
                {
                    blocked.push(format!("{k}: agent_calls_disabled"));
                }
                requirements[k] = controls;
            }
            Err(e) => blocked.push(format!("{k}: {e}")),
        }
    }
    let id = p.identity(home, &digest).ok();
    if id.is_none() {
        blocked.push("program_unavailable".into());
        operation_blocked.push("program_unavailable".into());
    }
    let storage_ready = if let Some(spec) = &p.service {
        match spec.storage_check(home) {
            Ok(()) => true,
            Err(_) => {
                operation_blocked.push("service_database_unavailable".into());
                false
            }
        }
    } else {
        true
    };
    let service_control_ready = storage_ready
        && p.service.is_some()
        && id.is_some()
        && ["factory.progress", "factory.rollout"]
            .iter()
            .all(|action| {
                guard(original, bundle, action).is_ok() && guard(home, bundle, action).is_ok()
            });
    let c = crate::capacity::current(home);
    let runtime = if guard(home, bundle, "sandbox.status").is_ok() {
        managed::execute(home, bundle, dir, "sandbox.status", None, "")?
    } else {
        Value::Null
    };
    if runtime["jobs_eligible"] != true || runtime["status"] != "connected" {
        blocked.push("runtime_unavailable".into());
        operation_blocked.push("runtime_unavailable".into());
    }
    Ok(
        json!({"status":runtime["status"],"backend":runtime["backend"],"program":name,"environment":p.environment,"lifecycle":lifecycle,"program_sha256":id,"ready":blocked.is_empty(),"blocked":blocked,"isolation":p.isolation,"pipelines":requirements,
        "rollout_ready":operation_blocked.is_empty(),"rollout_blocked":operation_blocked,
        "delivery":!p.health.is_empty() && guard(home,bundle,"factory.rollout").is_ok(),
        "storage_ready":storage_ready,"service_control_ready":service_control_ready,"service":p.service.as_ref().map(service::Service::summary),"automatic_repair":p.repair.is_some(),"limits":p.limits,"canary":p.canary,"continuous":p.continuous,"reconcile_upstream":p.reconcile_upstream,"approved_history":p.approved_history,"maintenance":p.maintenance.iter().map(|m|&m.kind).collect::<Vec<_>>(),"probe_seconds":p.probe_seconds,
        "resources":{"cpu":c.cpu_count,"ram_mib":c.ram_kb/1024,"free_mib":c.disk_free_bytes/(1024*1024),"parallel_jobs":c.parallel_jobs,"queue_capacity":c.queue_capacity}}),
    )
}

fn public(v: &Value) -> Value {
    let mut summary = json!({});
    for key in [
        "name",
        "program",
        "action",
        "status",
        "stage",
        "environment",
        "submitted_ms",
        "finished_ms",
        "retries",
        "reason",
        "next_ms",
        "timeline",
        "release",
        "changes",
        "maintenance",
        "corrections",
        "next_action",
        "budget",
        "service",
    ] {
        if let Some(field) = v.get(key) {
            summary[key] = field.clone();
        }
    }
    summary
}

struct Operation<'a> {
    home: &'a Home,
    bundle: &'a Bundle,
    dir: &'a Path,
    path: &'a Path,
    state: Value,
    program: Program,
    request: RequestData,
}
impl Operation<'_> {
    fn checkpoint(&self) -> Result<(), String> {
        if self
            .path
            .with_extension("cancel")
            .try_exists()
            .map_err(error)?
        {
            return Err("cancelled".into());
        }
        let action = self.state["action"].as_str().ok_or("invalid_action")?;
        guard(self.home, self.bundle, action)?;
        lifecycle::admits(self.dir, &self.request.program, self.request.op.as_deref())?;
        // Stopping and inspecting a service launch no workers. Keep these
        // available under resource pressure, with all authority checks intact.
        if !matches!(
            self.request.op.as_deref(),
            Some(
                "service-stop"
                    | "service-status"
                    | "service-verify"
                    | "service-backup"
                    | "service-restore"
            )
        ) {
            self.program.limits.check(self.home)?;
        }
        if self.request.backup.is_some() {
            guard(self.home, self.bundle, "factory.artifacts")?;
        }
        if self.deadline().is_some_and(|t| now() >= t) {
            return Err("program_timeout".into());
        }
        if self.request.deploy || !self.program.integration.is_empty() {
            guard(self.home, self.bundle, "factory.rollout")?;
        }
        if self.state["maintenance"]
            .as_str()
            .is_some_and(|k| k != "health")
        {
            guard(self.home, self.bundle, "factory.schedule")?;
        }
        if self.state["policy"] != self.bundle.policy_hash
            || crate::gate::load_vault_bundle(self.home)
                .map_err(error)?
                .policy_hash
                != self.bundle.policy_hash
        {
            return Err("policy_changed".into());
        }
        let (_, digest) = Program::load(self.home, &self.request.program)?;
        if self.state["pin"] != self.program.identity(self.home, &digest)? {
            return Err("program_changed".into());
        }
        Ok(())
    }
    fn child(&mut self, stage: &str, action: &str, data: Value) -> Result<Value, String> {
        self.checkpoint()?;
        if self.request.deploy
            && self
                .program
                .service
                .as_ref()
                .is_some_and(|s| s.rehearses(stage))
        {
            self.check_dependencies("accept-api")?;
            if self.state["timeline"]["accept-api"]["status"] != "completed" {
                return Err("dependency_incomplete".into());
            }
        } else {
            self.check_dependencies(stage)?;
        }
        if action != "factory.replay" {
            guard(self.home, self.bundle, action)?;
        }
        let id = evidence::hash(
            json!([self.state["name"], self.state["fingerprint"], stage])
                .to_string()
                .as_bytes(),
        );
        let name = format!("step-{}", &id[..32]);
        self.state["stage"] = json!(stage);
        self.state["status"] = json!("running");
        if self.state["timeline"].get(stage).is_none() {
            self.state["timeline"][stage] =
                json!({"job":name,"started_ms":now(),"status":"started"});
        }
        save(self.path, &self.state)?;
        // execute compares the entire typed fingerprint before adopting any prior result.
        let call = |tool: &str, body: &str| {
            #[cfg(test)]
            if let Some(result) =
                fixture::child(self.home, self.bundle, self.dir, tool, &name, body)
            {
                return result;
            }
            super::execute(self.home, self.bundle, self.dir, tool, Some(&name), body)
        };
        let mut result = call(action, &data.to_string())?;
        if result["status"] == "interrupted" && result["resumable"] == true {
            guard(self.home, self.bundle, "factory.resume")?;
            result = call("factory.resume", "")?;
        }
        if matches!(result["status"].as_str(), Some("queued" | "running")) {
            return Err("job_running".into());
        }
        if matches!(result["cleanup"].as_str(), Some("pending" | "unknown"))
            && guard(self.home, self.bundle, "factory.cancel").is_ok()
        {
            result = call("factory.cancel", "")?;
        }
        let reason = monitor::reason(&result);
        let step = &mut self.state["timeline"][stage];
        step["status"] = result["status"].clone();
        step["reason"] = json!(reason);
        step["duration_ms"] = json!(result["finished_ms"]
            .as_u64()
            .unwrap_or_else(now)
            .saturating_sub(result["submitted_ms"].as_u64().unwrap_or_default()));
        step["worker_ms"] = result["worker_ms"].clone();
        step["cache"] = result["build_cache"].clone();
        step["resumes"] = result["resume_count"].clone();
        step["estimated_cost_micros"] = result["estimated_cost_micros"].clone();
        step["agent_calls"] = result["agent_calls"].clone();
        step["quality"] = result["quality"].clone();
        step["attempt"] = result["attempt"].clone();
        save(self.path, &self.state)?;
        if action == "factory.execute" && guard(self.home, self.bundle, "factory.memory").is_ok() {
            let pipeline = data["pipeline"].as_str().ok_or("pipeline_required")?;
            if workflow::load(self.home, pipeline)?.0.requirements()["memory"] == true {
                let mut paths = vec![];
                if result["verification"] == "passed" && result["cleanup"] == "clear" {
                    let j = Job::inspect(&file(self.dir, "jobs", &name)?)?;
                    paths.extend(evidence::verified(self.home, &j)?.files.into_keys().take(8));
                }
                let goal = self.request.goal.chars().take(240).collect::<String>();
                remember(
                    self.dir,
                    pipeline,
                    json!({"job":name,"goal":goal,"result":result["status"],"stage":result["stage"],"reason":reason,"paths":paths,"attempt":result["attempt"]}),
                )?;
            }
        }
        if result["status"] != "completed" {
            return Err(reason.unwrap_or("interrupted_or_cancelled").into());
        }
        if result["cleanup"] != "clear" {
            return Err("cleanup_required".into());
        }
        Ok(result)
    }

    fn implement(&mut self, current: &Value) -> Result<Value, String> {
        let mut set = json!({});
        for k in self.program.pipelines.clone() {
            let (spec, pin, _) = workflow::definition(self.home, &k)?;
            let q = json!({"repo":spec.source.repo,"revision":spec.source.revision,"subdir":spec.source.subdir,"build":spec.source.build_name(),"isolation":self.program.isolation});
            let plan = self.child(&format!("prepare-{k}"), "factory.prepare", q)?;
            self.checkpoint()?;
            recipes::activate(self.home, &k, &pin, &plan["preparation"])?;
            let baseline = if self.program.continuous {
                current[&k]
                    .as_str()
                    .map(|id| -> Result<Option<String>, String> {
                        let job = Job::inspect(&file(self.dir, "jobs", id)?)?;
                        Ok((job.report["workflow_sha256"] == pin
                            || self.program.reconcile_upstream)
                            .then(|| id.to_owned()))
                    })
                    .transpose()?
                    .flatten()
            } else {
                None
            };
            let work = json!({"deadline_ms":self.deadline(),"program":self.request.deploy.then_some(&self.request.program),"baseline":baseline,"pipeline":k,"workflow_sha256":pin,"source_sha256":plan["source_sha256"],"goal":self.request.goal,"isolation":self.program.isolation,"files":self.request.files.get(&k).cloned().unwrap_or_default()});
            let report = self.child(&format!("verify-{k}"), "factory.execute", work)?;
            if report["verification"] != "passed"
                || report["workflow_sha256"] != pin
                || report["source_sha256"] != plan["source_sha256"]
            {
                return Err("verification_required".into());
            }
            let job = Job::inspect(&file(
                self.dir,
                "jobs",
                report["name"].as_str().ok_or("unknown_job")?,
            )?)?;
            evidence::check_publication(
                self.home,
                self.bundle,
                &evidence::verified(self.home, &job)?,
            )?;
            set[&k] = report["name"].clone();
        }
        self.state["changes"] = set.clone();
        save(self.path, &self.state)?;
        Ok(set)
    }
    fn invoke(
        &mut self,
        stage: &str,
        set: &Value,
        pipeline: &str,
        input: &str,
        expect: Option<&str>,
    ) -> Result<String, String> {
        let req = json!({"program":self.request.program,"change":set[pipeline],"pipeline":pipeline,"input":input,"expect":expect,"isolation":self.program.isolation});
        let result = self.child(stage, "factory.replay", req)?;
        Ok(result["output"]
            .as_str()
            .ok_or("output_missing")?
            .to_string())
    }
    fn probes(&mut self, set: &Value, label: &str) -> Result<(), String> {
        for k in self.program.pipelines.clone() {
            if let Some(c) = self
                .program
                .health
                .get(&k)
                .filter(|_| self.request.deploy || self.request.op.is_some())
            {
                let (input, expect) = (c.input.clone(), c.expect.clone());
                self.invoke(
                    &plan::health_stage(label, &k),
                    set,
                    &k,
                    &input,
                    Some(&expect),
                )?;
            }
        }
        if self.program.service.is_some() && (self.request.deploy || self.request.op.is_some()) {
            self.api_probe(set, label)?;
        }
        for i in 0..self.program.integration.len() {
            let chain = &self.program.integration[i];
            let path = chain.path.clone();
            let mut data = chain.input.clone();
            let expect = chain.expect.clone();
            for (n, k) in path.iter().enumerate() {
                let gate = (n + 1 == path.len()).then_some(expect.as_str());
                data = self.invoke(&format!("{label}-chain-{i}-{n}"), set, k, &data, gate)?;
            }
        }
        Ok(())
    }
    fn deployment_storage(&self) -> Result<(), String> {
        if self.request.deploy {
            if let Some(service) = &self.program.service {
                service
                    .storage_check(self.home)
                    .map_err(|_| "service_database_unavailable")?;
            }
        }
        Ok(())
    }

    fn run(&mut self) -> Result<(), String> {
        self.checkpoint()?;
        let release = file(self.dir, "releases", &self.request.program)?;
        // Read an atomic pointer. Only the final compare-and-swap holds the release lease.
        // Bind the base generation before a child can start. After a crash the
        // same action may finish, but cannot act on a different generation.
        let mut r = read(&release)?;
        if r["last_operation"] == self.state["name"] {
            self.state["release"] = r.clone();
            return if r["health"] == "rolled_back" || r["health"] == "failed" {
                Err("health_check_failed".into())
            } else {
                Ok(())
            };
        }
        let guarded = self
            .program
            .canary
            .as_ref()
            .is_some_and(canary::Gate::guarded);
        if guarded {
            self.reconcile_transition(&r)?;
        }
        if let Some(version) = self.state.get("base") {
            if version != generation(&r) {
                // A committed write can outlive its release. Recover the saved
                // response, but never re-execute that request on a new worker.
                if (self.request.api.is_some() || self.request.backup.is_some())
                    && self.recover_service_write()?
                {
                    return Ok(());
                }
                return Err("release_changed".into());
            }
        } else {
            self.state["base"] = generation(&r).clone();
            save(self.path, &self.state)?;
        }
        if self.state["maintenance"] == "repair"
            && (r["incidents"][0]["repair"] != self.state["name"]
                || r["incidents"][0]["status"] != "pending"
                || r["pin"] != self.state["pin"])
        {
            return Err("incident_changed".into());
        }
        let op = self.request.op.clone().unwrap_or_default();
        if matches!(
            op.as_str(),
            "request"
                | "service-start"
                | "service-status"
                | "service-stop"
                | "service-backup"
                | "service-verify"
                | "service-restore"
        ) {
            return self.service(&r, &op);
        }
        if !op.is_empty() && r["current"].is_null() {
            return Err("no_active_release".into());
        }
        if op == "invoke" {
            if r["health"] == "failed" {
                return Err("unhealthy_release".into());
            }
            let set = route(&r, self.state["name"].as_str().ok_or("invalid_operation")?);
            let key = self.request.pipeline.clone().ok_or("pipeline_required")?;
            let input = self.request.input.clone().unwrap_or_default();
            let expect = self.request.expect.clone();
            let output = self.invoke("invoke", set, &key, &input, expect.as_deref());
            if let Some(gate) = self
                .program
                .canary
                .as_ref()
                .filter(|_| set == &r["candidate"])
            {
                canary::observe(
                    &release,
                    self.dir,
                    &self.request.program,
                    gate,
                    &r,
                    &self.state,
                    &output,
                )?;
            }
            let output = output?;
            self.state["output"] = json!(output);
            self.state["changes"] = set.clone();
            return Ok(());
        }
        if guarded
            && (self.request.deploy || matches!(op.as_str(), "advance" | "check" | "rollback"))
        {
            self.settle_writes()?;
        }
        let mut failure = None;
        let mut held = None;
        let already_held = r["traffic"]["held"].is_string();
        let mut measured = r["traffic"].clone();
        if op.is_empty() {
            if self.request.deploy && !r["candidate"].is_null() {
                if !(guarded && r["traffic"]["held"].is_string()) {
                    return Err("rollout_in_progress".into());
                }
                r["candidate"] = Value::Null;
                r["traffic"] = Value::Null;
                r["percent"] = json!(100);
            }
            let expected = if self.state["maintenance"] == "dependencies" {
                let (name, files, unchanged) = self.dependency_target(&r["current"])?;
                if unchanged {
                    self.probes(&r["current"], "already-installed")?;
                    self.state["changes"] = r["current"].clone();
                    self.state["stage"] = json!("already-installed");
                    return Ok(());
                }
                Some((name, files))
            } else {
                None
            };
            self.deployment_storage()?;
            plan::merged_source(
                self.home,
                self.bundle,
                &self.request.program,
                &self.program,
                &self.request,
            )?;
            self.reserve()?;
            let set = self.implement(&r["current"])?;
            if self.request.deploy {
                plan::merged_change(self, &self.state["plan"]["merged_source"], &set)?;
            }
            if let Some((name, files)) = expected {
                let job = Job::inspect(&file(
                    self.dir,
                    "jobs",
                    set[&name].as_str().ok_or("unknown_job")?,
                )?)?;
                if evidence::verified(self.home, &job)?.files != files {
                    return Err("dependency_change_mismatch".into());
                }
            }
            if self.request.deploy || !self.program.integration.is_empty() {
                self.probes(&set, "accept").map_err(|e| {
                    if e == "output_mismatch" {
                        "integration_failed".into()
                    } else {
                        e
                    }
                })?;
            }
            if !self.request.deploy {
                return Ok(());
            }
            let first = self.program.rollout.first().copied().unwrap_or(100);
            if first == 100 || r["current"].is_null() || r["health"] == "failed" {
                promote(&mut r, set);
            } else {
                r["candidate"] = set;
                r["percent"] = json!(first);
                if self.program.merged_source.is_some() {
                    r["merged_source"] = self.state["plan"]["merged_source"].clone();
                }
                if let Some(gate) = &self.program.canary {
                    canary::begin(&mut r, &self.state["name"]);
                    canary::bind(&mut r, gate, &self.state["name"]);
                }
            }
            r["health"] = json!("passed");
        } else if op == "rollback" {
            let fallback = fallback(&r).ok_or("no_rollback_release")?;
            self.probes(&fallback, "rollback")?;
            rollback(&mut r, fallback);
            r["health"] = json!("passed");
        } else {
            let canary = !r["candidate"].is_null();
            if op == "advance" && !canary {
                return Err("no_canary".into());
            }
            if op == "advance" {
                plan::merged_change(self, &r["merged_source"], &r["candidate"])?;
            }
            let set = if canary {
                r["candidate"].clone()
            } else {
                r["current"].clone()
            };
            let check = self.probes(&set, "probe").and_then(|()| {
                if canary && self.program.canary.is_some() {
                    measured = read(&release)?["traffic"].clone();
                    r["traffic"] = measured.clone();
                    canary::evaluate(&mut r, self.program.canary.as_ref())?;
                }
                Ok(())
            });
            match check {
                Ok(()) => {
                    let ready = canary
                        && op == "advance"
                        && (self.program.canary.is_none() || r["traffic"]["decision"] == "ready");
                    let mut ready = ready;
                    if guarded && ready {
                        let target = r["current"].clone();
                        match self.test_rollback_target(&target) {
                            Ok(()) => (),
                            Err(e) if e == "rollback_target_unavailable" => {
                                ready = false;
                                held = Some(e);
                            }
                            Err(e) => return Err(e),
                        }
                    }
                    if ready {
                        let next = self
                            .program
                            .rollout
                            .iter()
                            .find(|&&n| n > r["percent"].as_u64().unwrap_or_default())
                            .copied()
                            .ok_or("invalid_rollout")?;
                        if next == 100 {
                            promote(&mut r, set);
                        } else {
                            r["percent"] = json!(next);
                            if let Some(gate) = &self.program.canary {
                                canary::begin(&mut r, &self.state["name"]);
                                canary::bind(&mut r, gate, &self.state["name"]);
                            }
                        }
                    }
                    r["health"] = json!("passed");
                    if guarded && !already_held && r["traffic"]["expired"] == true {
                        held = Some("canary_expired".into());
                    }
                    if let Some(reason) = &held {
                        r["traffic"]["decision"] = json!("paused");
                        r["traffic"]["held"] = json!(reason);
                    }
                }
                Err(e)
                    if matches!(
                        e.as_str(),
                        "output_mismatch"
                            | "worker_execution_failed"
                            | "worker_digest_mismatch"
                            | "canary_degraded"
                            | "canary_timed_out"
                            | "service_health_failed"
                            | "invalid_service_reply"
                    ) =>
                {
                    r["health"] = json!("failed");
                    if let Some(previous) = fallback(&r) {
                        if self.probes(&previous, "recovery").is_ok() {
                            rollback(&mut r, previous);
                            r["health"] = json!("rolled_back");
                        }
                    }
                    failure = Some(e);
                }
                Err(e) => return Err(e),
            }
        }
        self.deployment_storage()?;
        self.checkpoint()?;
        let _finish = lease(&self.path.with_extension("commit"))?.ok_or("factory_busy")?;
        self.checkpoint()?;
        if self.request.deploy {
            self.check_dependencies("publish")?;
            plan::merged_change(
                self,
                &self.state["plan"]["merged_source"],
                &self.state["changes"],
            )?;
        }
        let _lock = lease(&release.with_extension("lock"))?.ok_or("factory_busy")?;
        let live = read(&release)?;
        if generation(&live) != &self.state["base"] {
            return Err("release_changed".into());
        }
        if live["traffic"] != measured
            && self.program.canary.is_some()
            && failure.is_none()
            && op != "rollback"
        {
            return Err("factory_busy".into());
        }
        if live["current"] != r["current"]
            || live["candidate"] != r["candidate"]
            || live["percent"] != r["percent"]
            || (live["traffic"]["decision"] != "paused" && r["traffic"]["decision"] == "paused")
            || r["health"] == "failed"
        {
            r["generation"] = self.state["name"].clone();
        } else {
            r["generation"] = generation(&live).clone();
        }
        if r["candidate"].is_null() {
            r["traffic"] = Value::Null;
        }
        // Reconcile incident state written by the supervisor during a probe.
        r["incidents"] = live["incidents"].clone();
        incidents::record(
            &mut r,
            &self.state,
            failure.as_deref(),
            self.program.repair.is_some() && failure.as_deref() != Some("canary_timed_out"),
        );
        if let Some(reason) = &held {
            let mut stopped = r.clone();
            stopped["candidate"] = Value::Null;
            incidents::record(&mut stopped, &self.state, Some(reason), false);
            r["incidents"] = stopped["incidents"].clone();
        }
        if self.program.escalate {
            incidents::mark(self.dir, &self.request.program, &mut r, &self.state);
        }
        r["last_operation"] = self.state["name"].clone();
        r["policy"] = self.state["policy"].clone();
        r["pin"] = self.state["pin"].clone();
        automation::cleared(&mut r);
        r["checked_ms"] = json!(now());
        if failure.is_none() {
            r["last_success_ms"] = r["checked_ms"].clone();
        }
        let at = now();
        let deadline = self
            .program
            .canary
            .as_ref()
            .and_then(|gate| gate.deadline(&r["traffic"]));
        r["next_ms"] = json!(self.program.probe_seconds.map(|s| {
            let next = at + s * 1000;
            deadline.filter(|&t| t > at).map_or(next, |t| next.min(t))
        }));
        if guarded {
            if r["traffic"]["held"].is_string() {
                r["next_ms"] = Value::Null;
            }
            if r["generation"] != *generation(&live) || self.state.get("transition").is_some() {
                self.settle_writes()?;
                self.intend(&live, &r)?;
            }
            #[cfg(test)]
            fixture::interrupt("before");
        }
        save(&release, &r)?;
        if self.program.escalate {
            // The supervisor retries the enqueue from the durable release.
            let _ = incidents::sync(self.home, self.dir, &self.request.program);
        }
        #[cfg(test)]
        fixture::interrupt("after");
        if self.request.deploy {
            self.state["timeline"]["publish"] = json!({"status":"completed","finished_ms":now()});
        }
        self.state["release"] = r;
        if let Some(e) = failure {
            return Err(e);
        }
        Ok(())
    }
}

fn generation(r: &Value) -> &Value {
    r.get("generation").unwrap_or(&r["last_operation"])
}
fn route<'a>(release: &'a Value, key: &str) -> &'a Value {
    let hash = Sha256::digest(key.as_bytes());
    let bucket = u16::from_be_bytes([hash[0], hash[1]]) % 100;
    if !release["candidate"].is_null()
        && release["traffic"]["decision"] != "paused"
        && u64::from(bucket) < release["percent"].as_u64().unwrap_or(0)
    {
        &release["candidate"]
    } else {
        &release["current"]
    }
}
fn promote(r: &mut Value, set: Value) {
    r["previous"] = r["current"].clone();
    r["current"] = set;
    r["candidate"] = Value::Null;
    r["percent"] = json!(100);
}
fn fallback(r: &Value) -> Option<Value> {
    let target = if r["candidate"].is_null() {
        &r["previous"]
    } else {
        &r["current"]
    };
    target.is_object().then(|| target.clone())
}
fn rollback(r: &mut Value, set: Value) {
    if r["candidate"].is_null() {
        r["previous"] = Value::Null;
    }
    r["current"] = set;
    r["candidate"] = Value::Null;
    r["percent"] = json!(100);
}

fn project(v: &Value) -> Value {
    let mut summary = public(v);
    if let Some(plan) = v.get("plan") {
        summary["plan"] = plan.clone();
    }
    if let Some(output) = v.get("output") {
        summary["output"] = output.clone();
    }
    summary
}
fn execute_saved(
    original: &Home,
    bundle: &Bundle,
    dir: &Path,
    path: &Path,
    mut v: Value,
) -> Result<Value, String> {
    let result = (|| {
        let request: RequestData = serde_json::from_value(v["request"].clone()).map_err(error)?;
        let (program, _) = Program::load(original, &request.program)?;
        let home = program.isolation.scope(original);
        let mut operation = Operation {
            home: &home,
            bundle,
            dir,
            path,
            state: v.take(),
            program,
            request,
        };
        let outcome = operation.run();
        v = operation.state;
        outcome
    })();
    let mut result = result;
    let _terminal = lease(&path.with_extension("commit"))?.ok_or("factory_busy")?;
    if path.with_extension("cancel").try_exists().map_err(error)? {
        result = match plan::cancel_children(original, bundle, dir, &v) {
            Ok(true) => Err("cancelled".into()),
            Ok(false) => Err("job_running".into()),
            Err(e) => Err(e),
        };
    }
    let retries = v["retries"].as_u64().unwrap_or_default();
    match result {
        Ok(()) => {
            v["status"] = json!("completed");
            v["reason"] = Value::Null;
        }
        Err(e) if e == "cancelled" => {
            v["status"] = json!("cancelled");
            v["reason"] = Value::Null;
        }
        Err(e)
            if matches!(e.as_str(), "job_running" | "service_commit_uncertain")
                || (matches!(
                    e.as_str(),
                    "factory_busy" | "factory_queue_full" | "job_being_submitted"
                ) && retries < 5) =>
        {
            let wait = if matches!(e.as_str(), "job_running" | "service_commit_uncertain") {
                5000
            } else {
                v["retries"] = json!(retries + 1);
                1000 << retries
            };
            v["status"] = json!("waiting");
            v["reason"] = json!(e);
            v["next_ms"] = json!(now() + wait);
            save(path, &v)?;
            return Ok(project(&v));
        }
        Err(e) => {
            v["status"] = json!("failed");
            v["reason"] = json!(if e.len() < 96
                && e.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_:- .".contains(&c))
            {
                e
            } else {
                "operation_failed".into()
            });
        }
    }
    if let Some(reason) = v["reason"].as_str() {
        v["next_action"] = json!(automation::advice(reason));
    }
    if v["status"] == "failed" && v.get("transition").is_some() && v.get("release").is_none() {
        let reason = v["reason"]
            .as_str()
            .unwrap_or("transition_uncertain")
            .to_owned();
        let program = v["program"].as_str().ok_or("invalid_program")?.to_owned();
        automation::freeze(dir, &program, &reason)?;
    }
    v["finished_ms"] = json!(now());
    v.as_object_mut().ok_or("invalid_record")?.remove("request");
    v["next_ms"] = Value::Null;
    save(path, &v)?;
    Ok(project(&v))
}

fn dispatch(
    home: &Home,
    bundle: &Bundle,
    dir: &Path,
    name: &str,
    initial: Option<Value>,
    background: bool,
) -> Result<Value, String> {
    let path = file(dir, "operations", name)?;
    let marker = file(dir, "pending", name)?;
    let admission = lease(&dir.join("admission.lock"))?.ok_or("factory_busy")?;
    let mut v = read(&path)?;
    if let Some(new) = initial {
        if v.is_null() {
            lifecycle::admits(
                dir,
                new["program"].as_str().ok_or("invalid_program")?,
                new["request"]["op"].as_str(),
            )?;
            if records(dir, "pending")?.len() >= 16 {
                return Err("factory_queue_full".into());
            }
            save(&marker, &json!(true))?;
            save(&path, &new)?;
            v = new;
        } else if v["fingerprint"] != new["fingerprint"] {
            return Err("operation_name_conflict".into());
        }
    }
    if v.is_null() || !v["finished_ms"].is_null() {
        let _ = fs::remove_file(&marker);
        return Ok(project(&v));
    }
    if v["next_ms"].as_u64().unwrap_or_default() > now()
        && !path.with_extension("cancel").try_exists().map_err(error)?
    {
        return Ok(project(&v));
    }
    let Some(lock) = lease(&path.with_extension("lock"))? else {
        return Ok(project(&v));
    };
    drop(admission);
    let accepted = project(&v);
    let home = home.clone();
    let bundle = bundle.clone();
    let dir = dir.to_owned();
    let id = caller::current_caller();
    let run = move || {
        let _lock = lock;
        let result = caller::with_caller(id, || execute_saved(&home, &bundle, &dir, &path, v))?;
        if !result["finished_ms"].is_null() {
            let _ = fs::remove_file(marker);
        }
        Ok(result)
    };
    if background {
        thread::Builder::new()
            .name("factory-controller".into())
            .spawn(run)
            .map_err(error)?;
        Ok(accepted)
    } else {
        run()
    }
}

struct Context<'a> {
    home: &'a Home,
    bundle: &'a Bundle,
    dir: &'a Path,
    background: bool,
}
impl Context<'_> {
    fn start(
        &self,
        action: &str,
        name: &str,
        req: RequestData,
        kind: Option<&str>,
    ) -> Result<Value, String> {
        let (p, digest) = Program::load(self.home, &req.program)?;
        let home = &p.isolation.scope(self.home);
        guard(self.home, self.bundle, action)?;
        guard(home, self.bundle, action)?;
        let pin = p.identity(home, &digest)?;
        req.validate(action, &p, &pin)?;
        if req.deploy || !p.integration.is_empty() {
            guard(home, self.bundle, "factory.rollout")?;
        }
        let plan = if action == "factory.objective" && kind != Some("dependencies") {
            let mut plan = plan::describe(home, &p, req.deploy)?;
            if let Some(limits) = &req.constraints {
                limits.check(&plan["estimate"])?;
            }
            if let Some((digest, _)) =
                plan::merged_source(home, self.bundle, &req.program, &p, &req)?
            {
                plan["merged_source"] = json!(digest);
            }
            plan
        } else {
            Value::Null
        };
        let fingerprint = evidence::hash(json!([action, req, kind]).to_string().as_bytes());
        let v = json!({"plan":plan,"environment":p.environment,"action":action,"name":name,"fingerprint":fingerprint,"request":req,"program":req.program,"maintenance":kind,"pin":pin,"policy":self.bundle.policy_hash,"status":"queued","submitted_ms":now(),"retries":0,"timeline":{}});
        dispatch(
            self.home,
            self.bundle,
            self.dir,
            name,
            Some(v),
            self.background,
        )
    }

    fn schedule(&self, name: &str, text: &str) -> Result<Value, String> {
        if text.contains(':') {
            return self.lifecycle(name, text);
        }
        if text == "start" {
            lifecycle::admits(self.dir, name, None)?;
        }
        if text == "prune" {
            return self.prune(name);
        }
        let path = file(self.dir, "schedules", name)?;
        let _lock = lease(&path.with_extension("lock"))?.ok_or("factory_busy")?;
        let mut v = read(&path)?;
        match text {
            "start" => {
                let (p, digest) = Program::load(self.home, name)?;
                let home = &p.isolation.scope(self.home);
                if p.maintenance
                    .iter()
                    .any(|task| !matches!(task.kind.as_str(), "invoke" | "prune" | "recovery"))
                {
                    guard(home, self.bundle, "factory.objective")?;
                }
                if p.maintenance.iter().any(|task| {
                    matches!(task.kind.as_str(), "invoke" | "prune" | "recovery") || task.deploy
                }) {
                    guard(home, self.bundle, "factory.rollout")?;
                }
                if p.maintenance
                    .iter()
                    .any(|task| matches!(task.kind.as_str(), "prune" | "recovery"))
                {
                    guard(home, self.bundle, "factory.artifacts")?;
                }
                guard(home, self.bundle, "factory.schedule")?;
                let pin = p.identity(home, &digest)?;
                let interval = p.interval_seconds.ok_or("maintenance_disabled")?;
                if v["enabled"] != true || v["pin"] != pin || v["policy"] != self.bundle.policy_hash
                {
                    v = json!({"enabled":true,"next_ms":now(),"index":0,"interval_seconds":interval,"pin":pin,"policy":self.bundle.policy_hash});
                    save(&path, &v)?;
                }
            }
            "stop" => {
                automation::cleared(&mut v);
                v["enabled"] = json!(false);
                save(&path, &v)?;
            }
            "" | "status" => self.refresh("schedules", name, &mut v)?,
            _ => return Err("invalid_schedule".into()),
        }
        Ok(v)
    }
    fn due(&self, section: &str, name: &str) -> Result<(), String> {
        let path = file(self.dir, section, name)?;
        let _lock = lease(&path.with_extension("lock"))?.ok_or("factory_busy")?;
        let mut v = read(&path)?;
        let maintenance = section == "schedules";
        self.refresh(section, name, &mut v)?;
        if v["blocked"] == true || maintenance && v["enabled"] != true {
            return Ok(());
        }
        if !maintenance && v["incidents"][0]["status"] == "pending" {
            drop(_lock);
            return self.repair(name, &v);
        }
        let Some(due) = v["next_ms"].as_u64().filter(|t| *t <= now()) else {
            return Ok(());
        };
        let (p, digest) = Program::load(self.home, name)?;
        let home = &p.isolation.scope(self.home);
        let pin = p.identity(home, &digest)?;
        if v["pin"] != pin || v["policy"] != self.bundle.policy_hash {
            return Err("schedule_changed".into());
        }
        let mut req = RequestData {
            program: name.into(),
            program_sha256: Some(pin),
            ..Default::default()
        };
        let key = evidence::hash(json!([name, section, due]).to_string().as_bytes());
        let op = format!("auto-{}", &key[..28]);
        if maintenance {
            guard(home, self.bundle, "factory.schedule")?;
            if let Some(last) = v["last_operation"].as_str() {
                let prev = read(&file(self.dir, "operations", last)?)?;
                if prev["finished_ms"].is_null() {
                    return Ok(());
                }
            }
            let index = v["index"].as_u64().unwrap_or_default() as usize;
            let task = p.maintenance.get(index).ok_or("maintenance_disabled")?;
            if task.kind == "prune" {
                v["last_prune"] = self.prune(name)?;
                v["last_status"] = json!("completed");
                v["last_success_ms"] = json!(now());
                v["last_operation"] = Value::Null;
            } else {
                let action = if task.kind == "recovery" {
                    req.op = Some("service-backup".into());
                    req.backup = Some(service::Backup::schedule(task.slot.ok_or("invalid_slot")?));
                    "factory.rollout"
                } else if let Some(run) = &task.run {
                    req.op = Some("invoke".into());
                    req.pipeline = Some(p.pipelines[0].clone());
                    req.input = Some(run.input.clone());
                    req.expect = Some(run.expect.clone());
                    "factory.rollout"
                } else {
                    req.goal = task.goal.clone();
                    req.files = task.files.clone();
                    req.deploy = task.deploy;
                    "factory.objective"
                };
                let started = self.start(action, &op, req, Some(&task.kind))?;
                v["last_operation"] = json!(op);
                v["last_status"] = started["status"].clone();
            }
            automation::cleared(&mut v);
            v["last_kind"] = json!(task.kind);
            v["index"] = json!((index + 1) % p.maintenance.len());
            v["next_ms"] = json!(now() + p.interval_seconds.ok_or("maintenance_disabled")? * 1000);
            save(&path, &v)?;
        } else {
            req.op = Some(
                if v["candidate"].is_null() {
                    "check"
                } else {
                    "advance"
                }
                .into(),
            );
            // The operation takes the same release lease. Allow it to start
            // only after the due record is read. A second tick uses the same ID.
            drop(_lock);
            let result = self.start("factory.rollout", &op, req, Some("health"))?;
            if result["status"] == "failed" {
                let _guard = lease(&path.with_extension("lock"))?.ok_or("factory_busy")?;
                v = read(&path)?;
                if v["next_ms"] == due
                    && p.canary.as_ref().is_some_and(canary::Gate::guarded)
                    && automation::uncertain(result["reason"].as_str().unwrap_or_default())
                {
                    return Err(result["reason"]
                        .as_str()
                        .unwrap_or("transition_uncertain")
                        .into());
                }
                if v["next_ms"] == due {
                    v["next_ms"] = json!(now() + p.probe_seconds.ok_or("probes_disabled")? * 1000);
                    v["last_probe_error"] = result["reason"].clone();
                    save(&path, &v)?;
                }
            }
        }
        Ok(())
    }
}

pub(crate) fn supervise(home: &Home) {
    let Ok(root) = paths::confined_join(&home.root, Path::new("factory/installed")) else {
        return;
    };
    let Ok(scopes) = fs::read_dir(root) else {
        return;
    };
    let Ok(bundle) = crate::gate::load_vault_bundle(home) else {
        return;
    };
    for entry in scopes.flatten() {
        let scope = entry.file_name();
        let Some(scope) = scope.to_str() else {
            continue;
        };
        let id = if scope == "operator" {
            None
        } else if let Some(id) = scope.strip_prefix("caller-").filter(|s| caller::safe_id(s)) {
            Some(id.to_owned())
        } else {
            continue;
        };
        caller::with_caller(id, || {
            let Ok(dir) = crate::factory::directory(home) else {
                return;
            };
            if let Ok(Some(_guard)) = super::lease(&home.root.join("factory.lock")) {
                super::managed::session::reap(&dir);
            }
            if guard(home, &bundle, "factory.metrics").is_ok()
                && dir.join("metric-history.json").is_file()
            {
                let _ = targets::sample(&dir, None);
            }
            let ctx = Context {
                home,
                bundle: &bundle,
                dir: &dir,
                background: true,
            };
            for name in records(&dir, "pending").unwrap_or_default() {
                if let Err(e) = dispatch(home, &bundle, &dir, &name, None, true) {
                    if e != "factory_busy" {
                        eprintln!("factory: pending operation unavailable");
                    }
                }
            }
            for name in records(&dir, "releases").unwrap_or_default() {
                let _ = incidents::sync(home, &dir, &name);
            }
            for section in ["schedules", "releases"] {
                for name in records(&dir, section).unwrap_or_default() {
                    if lifecycle::admits(&dir, &name, None).is_ok()
                        && ctx.tick(section, &name).is_err()
                    {
                        eprintln!("factory: timer state unavailable");
                    }
                }
            }
        });
    }
}

pub(super) use plan::cancel;

pub(super) fn execute(
    home: &Home,
    bundle: &Bundle,
    dir: &Path,
    action: &str,
    target: Option<&str>,
    text: &str,
) -> Result<Value, String> {
    guard(home, bundle, action)?;
    for folder in [
        "memory",
        "lifecycle",
        "operations",
        "schedules",
        "releases",
        "pending",
        "budgets",
        "traffic",
        "services",
    ] {
        fs::create_dir_all(paths::confined_join(dir, Path::new(folder))?).map_err(error)?;
    }
    let ctx = Context {
        home,
        bundle,
        dir,
        background: !matches!(caller::current_origin(), None | Some(Origin::Direct)),
    };
    if action == "factory.progress" && target.is_none() {
        let mut view = history(dir)?;
        incidents::readback(home, dir, &mut view)?;
        return Ok(view);
    }
    if action == "factory.negotiate" && target.is_none() {
        let root = paths::confined_join(&home.root, Path::new("factory"))?;
        return Ok(json!({"programs":records(&root,"programs")?}));
    }
    let name = name_of(target)?;
    match action {
        "factory.negotiate" => plan::simulate(home, bundle, dir, name, text),
        "factory.memory"
            if serde_json::from_str::<Value>(text).is_ok_and(|v| v == json!({"program":true})) =>
        {
            lifecycle::knowledge(home, dir, name)
        }
        "factory.memory" => {
            if workflow::load(home, name)?.0.requirements()["memory"] != true {
                return Err("memory_disabled".into());
            }
            if text.is_empty() {
                return memory(dir, name);
            }
            if text.trim().is_empty() || text.len() > 512 {
                return Err("invalid_note".into());
            }
            remember(dir, name, json!({"note":text}))
        }
        "factory.progress" if text == "recovery" => continuity::recovery(dir, name),
        "factory.progress" if text == "incident" => continuity::incident(home, dir, name),
        "factory.progress" if text == "documentation" => {
            lifecycle::documentation(home, bundle, dir, name)
        }
        "factory.progress" if !text.is_empty() => plan::notification(home, bundle, dir, name, text),
        "factory.progress" => {
            let v = read(&file(dir, "operations", name)?)?;
            if v.is_null() {
                return Err("operation_not_found".into());
            }
            Ok(project(&v))
        }
        "factory.schedule" => ctx.schedule(name, text),
        _ => ctx.start(
            action,
            name,
            serde_json::from_str(text).map_err(|_| "invalid_operation")?,
            None,
        ),
    }
}

pub(super) fn history(dir: &Path) -> Result<Value, String> {
    let mut recent = std::collections::BinaryHeap::new();
    for name in records(dir, "operations")? {
        let path = file(dir, "operations", &name)?;
        recent.push(std::cmp::Reverse((
            fs::metadata(&path)
                .and_then(|m| m.modified())
                .map_err(error)?,
            path,
        )));
        if recent.len() > 32 {
            recent.pop();
        }
    }
    let mut states = vec![];
    let mut stages = BTreeMap::<String, u64>::new();
    for std::cmp::Reverse((_, path)) in recent.into_sorted_vec() {
        let v = public(&read(&path)?);
        if let Some(timeline) = v["timeline"].as_object() {
            for (stage, step) in timeline {
                let total = stages
                    .entry(stage.split('-').next().unwrap_or_default().to_string())
                    .or_default();
                *total = total.saturating_add(step["duration_ms"].as_u64().unwrap_or_default());
            }
        }
        states.push(v);
    }
    let trends=states.chunks(8).map(|group|json!({"count":group.len(),"passed":group.iter().filter(|v|v["status"]=="completed").count(),"failed":group.iter().filter(|v|v["status"]=="failed").count()})).collect::<Vec<_>>();
    let bottleneck = stages
        .iter()
        .max_by_key(|(_, ms)| *ms)
        .map(|(stage, ms)| json!({"stage":stage,"total_ms":ms}));
    let mut releases = json!({});
    for name in records(dir, "releases")? {
        releases[&name] = read(&file(dir, "releases", &name)?)?;
    }
    let mut budgets = json!({});
    for name in records(dir, "budgets")? {
        budgets[&name] = budget::summary(read(&file(dir, "budgets", &name)?)?);
    }
    let mut lifecycle = json!({});
    for name in records(dir, "lifecycle")? {
        lifecycle[&name] = read(&file(dir, "lifecycle", &name)?)?;
    }
    let mut schedules = json!({});
    for name in records(dir, "schedules")? {
        schedules[&name] = read(&file(dir, "schedules", &name)?)?;
    }
    Ok(
        json!({"lifecycle":lifecycle,"budgets":budgets,"schedules":schedules,"operations":states,"trends":trends,"bottleneck":bottleneck,"releases":releases}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn program_controls_require_closed_groups_and_checked_limits() {
        let folder = tempfile::tempdir().unwrap();
        let home = Home::new(folder.path());
        let path = home.root.join("factory/programs/group.json");
        let check = |p: Value| {
            save(&path, &p).unwrap();
            Program::load(&home, "group").is_ok()
        };
        let body = json!({"pipelines":["sales","fees"],"isolation":"container","rollout":[5,25,100],
            "health":{"sales":{"input":"x","expect":"y"},"fees":{"input":"","expect":"0"}},
            "probeSeconds":60,"integration":[{"path":["sales","fees"],"input":"1","expect":"2"}]});
        assert!(check(body.clone()));
        let mut p = json!({"pipelines":["app"],"isolation":"container","continuous":true,
            "health":{"app":{"input":"x","expect":"y"}},"intervalSeconds":60,
            "maintenance":[{"kind":"prune"}]});
        assert!(!check(p.clone()));
        p["limits"] = json!({"snapshotRetentionDays":1});
        assert!(check(p.clone()));
        p["maintenance"][0] = json!({"kind":"invoke","run":{"input":"test","expect":"ok"}});
        assert!(check(p.clone()));
        p["maintenance"][0]["deploy"] = json!(true);
        assert!(!check(p.clone()));
        p["maintenance"][0] = json!({"kind":"dependencies","goal":"update","files":{"app":{"requirements.txt":"pin"}}});
        assert!(check(p.clone()));
        p["continuous"] = json!(false);
        assert!(!check(p));
        for (field, value) in [
            ("pipelines", json!(["sales", "sales"])),
            ("health", json!({"sales":{"input":"","expect":""}})),
            ("rollout", json!([45, 10, 100])),
            ("rollout", json!([20])),
            ("probeSeconds", json!(0)),
            (
                "integration",
                json!([{"path":["sales","other"],"input":"","expect":""}]),
            ),
            ("intervalSeconds", json!(60)),
            ("isolation", json!("native")),
            ("shell", json!("true")),
        ] {
            let mut bad = body.clone();
            bad[field] = value;
            assert!(!check(bad), "{field}");
        }
    }
    #[test]
    fn deterministic_canary_has_one_checked_rollback_target() {
        let mut r = Value::Null;
        promote(&mut r, json!({"a":"first","b":"second"}));
        assert!(fallback(&r).is_none());
        r["candidate"] = json!({"a":"third","b":"fourth"});
        r["percent"] = json!(10);
        let picks = (0..1000)
            .filter(|id| route(&r, &id.to_string()) == &r["candidate"])
            .count();
        assert!((70..130).contains(&picks));
        let target = fallback(&r).unwrap();
        rollback(&mut r, target.clone());
        assert_eq!(*route(&r, "trial"), target);
        assert!(r["candidate"].is_null());
    }
    #[test]
    fn history_withholds_raw_work_and_scopes_memory() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        fs::create_dir_all(dir.join("memory")).unwrap();
        for n in 0..11 {
            remember(
                dir,
                "sales",
                json!({"job":format!("job-{n}"),"note":"hidden"}),
            )
            .unwrap();
        }
        assert_eq!(memory(dir, "sales").unwrap().as_array().unwrap().len(), 8);
        assert_eq!(memory(dir, "other").unwrap(), json!([]));
        assert!(memory(dir, "../../wrong").is_err());
        let op = json!({"name":"check","request":{"goal":"private"},"output":"private","status":"completed",
           "timeline":{"verify-sales":{"duration_ms":44},"probe-sales":{"duration_ms":12}}});
        save(&file(dir, "operations", "check").unwrap(), &op).unwrap();
        let view = history(dir).unwrap();
        assert!(!view.to_string().contains("private"));
        assert_eq!(view["bottleneck"]["stage"], "verify");
        assert_eq!(view["trends"][0]["passed"], 1);
    }
}

/// Disposable controller with scripted workers. Evidence is still signed and verified.
#[cfg(test)]
mod fixture {
    use super::*;
    use std::{cell::RefCell, rc::Rc};

    pub(super) type Worker = Rc<dyn Fn(&str, &str, &str) -> Result<String, String>>;
    thread_local! {
        static WORKER: RefCell<Option<Worker>> = const { RefCell::new(None) };
        static CRASH: RefCell<Option<&'static str>> = const { RefCell::new(None) };
        static WRITES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    pub(super) struct Fixture {
        _root: tempfile::TempDir,
        pub home: Home,
        pub bundle: Bundle,
        pub dir: PathBuf,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            WORKER.with(|w| w.replace(None));
        }
    }

    fn copy_tree(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let dest = to.join(entry.file_name());
            if entry.path().is_dir() {
                copy_tree(&entry.path(), &dest);
            } else {
                fs::copy(entry.path(), dest).unwrap();
            }
        }
    }

    impl Fixture {
        pub fn new(program: Value) -> Self {
            let root = tempfile::tempdir().unwrap();
            let home = Home::new(root.path());
            home.ensure_layout().unwrap();
            copy_tree(
                &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("trusted"),
                &home.vault_dir(),
            );
            fs::write(
                crate::capacity::stub_path(&home),
                "ram_kb 16777216\ncpu_count 8\n",
            )
            .unwrap();
            let names = program["pipelines"].as_array().unwrap().clone();
            let repos: Vec<String> = names
                .iter()
                .map(|n| format!("local:{}", n.as_str().unwrap()))
                .collect();
            save(
                &home.root.join("factory/runtime.json"),
                &json!({"backend":"docker","image":"builder","repositories":repos}),
            )
            .unwrap();
            for name in names {
                let name = name.as_str().unwrap();
                let source = json!({"repo":format!("local:{name}"),"backend":"docker","revision":"a".repeat(40),
                    "build":"python","archive_sha256":"b".repeat(64)});
                save(&home.root.join(format!("factory/pipelines/{name}/factory.yaml")),
                    &json!({"apiVersion":"useless.os/v1alpha1","kind":"SoftwareFactory",
                    "spec":{"source":source,"editable":["worker.py"],"holdouts":[{"input":"x","expect":"y"}]}})).unwrap();
            }
            save(&home.root.join("factory/programs/app.json"), &program).unwrap();
            let bundle = crate::gate::load_vault_bundle(&home).unwrap();
            let dir = home.root.join("factory/installed/operator");
            fs::create_dir_all(dir.join("jobs")).unwrap();
            let fixture = Fixture {
                _root: root,
                home,
                bundle,
                dir,
            };
            fixture.worker(|_, _, input| Ok(input.to_owned()));
            fixture
        }

        pub fn worker(&self, f: impl Fn(&str, &str, &str) -> Result<String, String> + 'static) {
            WORKER.with(|w| w.replace(Some(Rc::new(f))));
        }

        pub fn call(&self, action: &str, name: &str, body: Value) -> Value {
            let text = if body.is_null() {
                String::new()
            } else {
                body.to_string()
            };
            execute(
                &self.home,
                &self.bundle,
                &self.dir,
                action,
                Some(name),
                &text,
            )
            .unwrap()
        }

        pub fn deploy(&self, name: &str) -> Value {
            self.call(
                "factory.objective",
                name,
                json!({"program":"app","goal":"change","deploy":true}),
            )
        }

        pub fn rollout(&self, name: &str, op: &str) -> Value {
            self.call("factory.rollout", name, json!({"program":"app","op":op}))
        }

        pub fn release(&self) -> Value {
            read(&file(&self.dir, "releases", "app").unwrap()).unwrap()
        }
    }

    pub(super) fn lease(path: &Path) -> Result<Option<fs::File>, String> {
        let scripted = WORKER.with(|w| w.borrow().is_some());
        for _ in 0..if scripted { 200 } else { 0 } {
            if let Some(held) = crate::factory::jobs::lease(path)? {
                return Ok(Some(held));
            }
            thread::sleep(Duration::from_millis(5));
        }
        crate::factory::jobs::lease(path)
    }

    pub(super) fn interrupt(point: &str) {
        if point == "after" {
            WRITES.with(|w| w.set(w.get() + 1));
        }
        if CRASH.with(|c| c.borrow().is_some_and(|at| at == point)) {
            CRASH.with(|c| c.replace(None));
            std::panic::resume_unwind(Box::new("injected interruption"));
        }
    }

    pub(super) fn writes() -> usize {
        WRITES.with(std::cell::Cell::get)
    }

    impl Fixture {
        pub fn crash(&self, point: &'static str, name: &str, op: &str) {
            CRASH.with(|c| c.replace(Some(point)));
            let body = json!({"program":"app","op":op}).to_string();
            let died = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                execute(
                    &self.home,
                    &self.bundle,
                    &self.dir,
                    "factory.rollout",
                    Some(name),
                    &body,
                )
            }));
            assert!(died.is_err());
        }

        pub fn resume(&self, name: &str) -> Value {
            dispatch(&self.home, &self.bundle, &self.dir, name, None, false).unwrap()
        }

        pub fn tick(&self) {
            let ctx = Context {
                home: &self.home,
                bundle: &self.bundle,
                dir: &self.dir,
                background: false,
            };
            ctx.tick("releases", "app").unwrap();
        }

        pub fn invoke(&self, name: &str) -> Value {
            self.call(
                "factory.rollout",
                name,
                json!({"program":"app","op":"invoke","pipeline":"web","input":"traffic"}),
            )
        }
    }

    pub(super) fn child(
        home: &Home,
        bundle: &Bundle,
        dir: &Path,
        tool: &str,
        name: &str,
        body: &str,
    ) -> Option<Result<Value, String>> {
        let worker = WORKER.with(|w| w.borrow().clone())?;
        let path = file(dir, "jobs", name).unwrap();
        if path.exists() {
            return Some(Ok(Job::inspect(&path).unwrap().report));
        }
        let req: Value = serde_json::from_str(body).unwrap();
        let mut job = crate::factory::jobs::tests::record(path);
        job.profile = managed::profile(home).unwrap().1;
        job.report["name"] = json!(name);
        job.report["tool"] = json!(tool);
        job.report["isolation"] = req["isolation"].clone();
        job.report["policy_sha256"] = json!(bundle.policy_hash);
        job.report["status"] = json!("completed");
        job.report["cleanup"] = json!("clear");
        job.report["verified"] = json!(true);
        match tool {
            "factory.prepare" => {
                let key = req["repo"].as_str().unwrap().trim_start_matches("local:");
                let (spec, _, _) = workflow::definition(home, key).unwrap();
                job.report["source_sha256"] = json!(spec.source.archive_sha256);
                job.report["preparation"] = json!({"ready":true,"source":spec.source,
                    "source_sha256":spec.source.archive_sha256});
            }
            "factory.execute" => {
                let key = req["pipeline"].as_str().unwrap();
                let (spec, pin, _) = workflow::definition(home, key).unwrap();
                job.report["pipeline"] = json!(key);
                job.report["workflow_sha256"] = json!(pin);
                job.report["source_sha256"] = req["source_sha256"].clone();
                job.report["verification"] = json!("passed");
                let inputs = BTreeMap::from([("worker.py".to_owned(), Some("old\n".to_owned()))]);
                let files = BTreeMap::from([("worker.py".to_owned(), Some(format!("{name}\n")))]);
                let inventory = json!({"packages":[],"output":{"name":"worker.py","sha256":"c".repeat(64)},
                    "sources":{},"partial":false});
                evidence::store(
                    home,
                    bundle,
                    &mut job,
                    &spec,
                    evidence::Change {
                        inputs: &inputs,
                        files: &files,
                        executable: &[],
                        inventory,
                        snapshot: Value::Null,
                    },
                )
                .unwrap();
            }
            "factory.replay" => {
                let output = worker(
                    req["pipeline"].as_str().unwrap(),
                    req["change"].as_str().unwrap(),
                    req["input"].as_str().unwrap(),
                );
                match output {
                    Ok(out) if req["expect"].is_null() || req["expect"] == out.as_str() => {
                        job.report["output"] = json!(out);
                    }
                    Ok(_) => {
                        job.report["status"] = json!("failed");
                        job.report["error"] = json!("output_mismatch");
                    }
                    Err(reason) => {
                        job.report["status"] = json!("failed");
                        job.report["error"] = json!(reason);
                    }
                }
            }
            other => panic!("unexpected fixture tool {other}"),
        }
        job.save().unwrap();
        Some(Ok(job.report))
    }
}
