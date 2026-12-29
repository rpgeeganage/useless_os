//! Device-owned pipelines. The caller supplies an objective or candidate,
//! never the checks, agent endpoints, publication target or retry budget.
use super::{delivery, evidence, integrations, managed, matches_output, name_of, recipes, Job};
use crate::{bundle::Bundle, capacity, paths, state::Home};
use managed::workspace::{Changes, Sources, Workspace};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::Path,
    time::{Duration, Instant},
};

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Work {
    #[serde(default, skip_serializing_if = "crate::factory::Isolation::is_default")]
    pub(super) isolation: crate::factory::Isolation,
    pipeline: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    workflow_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_sha256: Option<String>,
    #[serde(default)]
    goal: String,
    #[serde(default)]
    files: Changes,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    renames: BTreeMap<String, String>,
    event: Option<String>,
    signal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    baseline: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    program: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    deadline_ms: Option<u64>,
}

// Private job state. Never returned by status, discovery or the console.
#[derive(Deserialize, Serialize)]
pub(super) struct Candidate {
    pub work: Work,
    files: Changes,
    executable: Vec<String>,
    pub profile: String,
    pub expires_ms: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Document {
    api_version: String,
    kind: String,
    spec: Spec,
}

#[derive(Deserialize, Default, Serialize)]
#[serde(deny_unknown_fields)]
struct Agents {
    planner: Option<String>,
    builder: Option<String>,
    reviewer: Option<String>,
    #[serde(rename = "secondReviewer")]
    second_reviewer: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Case {
    input: String,
    expect: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Mutation {
    path: String,
    find: String,
    replace: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Spec {
    #[serde(default)]
    use_memory: bool,
    #[serde(default)]
    integration_cases: Vec<Case>,
    max_case_ms: Option<u64>,
    #[serde(default)]
    mutations: Vec<Mutation>,
    #[serde(default)]
    pub share_build: bool,
    pub source: managed::Project,
    pub(super) editable: Vec<String>,
    #[serde(default)]
    context: Vec<String>,
    #[serde(default)]
    checks: Vec<String>,
    #[serde(default)]
    pinned_files: BTreeMap<String, String>,
    holdouts: Vec<Case>,
    min_coverage_percent: Option<u64>,
    #[serde(default)]
    reproduce: bool,
    #[serde(default)]
    agents: Agents,
    #[serde(default)]
    events: Vec<String>,
    #[serde(default)]
    resumable: bool,
    cost_per_call_micros: Option<u32>,
    max_attempts: Option<u64>,
    max_agent_calls: Option<u64>,
    timeout_seconds: Option<u64>,
    pub publish: Option<delivery::Destination>,
}

pub(super) fn device_file(home: &Home, relative: &str, max: u64) -> Result<Vec<u8>, String> {
    let path = Path::new(relative);
    let file = paths::confined_join(&home.root, path)?;
    if !file.is_file() {
        return Err("device_file_missing".into());
    }
    let mut raw = vec![];
    paths::open_read(&home.root, path)?
        .take(max + 1)
        .read_to_end(&mut raw)
        .map_err(|_| "device_file_unreadable")?;
    if raw.len() as u64 > max {
        return Err("device_file_too_large".into());
    }
    Ok(raw)
}

fn safe_file(name: &str) -> bool {
    name.len() <= 200
        && name
            .split('/')
            .all(|part| managed::valid_part(part) && !part.starts_with('.'))
}

fn valid_event(s: &str) -> bool {
    matches!(s, "alert" | "test_failure" | "github_issue")
}

impl Spec {
    fn validate(&self) -> Result<(), String> {
        if self.editable.is_empty()
            || self.editable.len() + self.context.len() + self.pinned_files.len() > 24
            || self
                .editable
                .iter()
                .chain(&self.context)
                .chain(self.pinned_files.keys())
                .any(|p| !safe_file(p))
            || self.source.subdir.split('/').any(|s| s.starts_with('.'))
            || self.pinned_files.iter().any(|(name, hash)| {
                self.editable.contains(name)
                    || hash.len() != 64
                    || hash.bytes().any(|c| c.is_ascii_uppercase())
                    || !hash.bytes().all(|c| c.is_ascii_hexdigit())
            })
            || self
                .min_coverage_percent
                .is_some_and(|n| !(1..=100).contains(&n) || self.source.build_name() != "python")
            || self.agents.second_reviewer.as_ref().is_some_and(|second| {
                self.agents
                    .reviewer
                    .as_ref()
                    .is_none_or(|first| first == second)
                    || self.calls() < 2
            })
            || self.integration_cases.len() > 12
            || self.max_case_ms.is_some_and(|n| !(1..=30000).contains(&n))
            || self.mutations.len() > 4
            || self.mutations.iter().any(|m| {
                !self.editable.contains(&m.path)
                    || m.find.is_empty()
                    || m.find == m.replace
                    || m.find.len() > 256
                    || m.replace.len() > 256
                    || m.replace.contains('\0')
            })
            || self.holdouts.is_empty()
            || self.holdouts.len() > 12
            || self
                .holdouts
                .iter()
                .chain(&self.integration_cases)
                .any(|v| v.input.len() > 8192 || v.expect.len() > 8192)
            || self.checks.len() > 5
            || self.checks.iter().any(|c| {
                !matches!(
                    c.as_str(),
                    "ruff" | "mypy" | "pytest" | "bandit" | "gitleaks"
                )
            })
            || self.events.iter().any(|e| !valid_event(e))
            || (!self.events.is_empty()
                && (self.agents.planner.is_none() || self.agents.builder.is_none()))
            || !(1..=3).contains(&self.attempts())
            || !(1..=8).contains(&self.calls())
            || !(5..=1800).contains(&self.seconds())
        {
            return Err("invalid_pipeline".into());
        }
        for agent in [
            &self.agents.planner,
            &self.agents.builder,
            &self.agents.reviewer,
            &self.agents.second_reviewer,
        ]
        .into_iter()
        .flatten()
        {
            name_of(Some(agent))?;
        }
        if let Some(dest) = &self.publish {
            dest.validate(&self.source)?;
        }
        Ok(())
    }
    fn attempts(&self) -> u64 {
        self.max_attempts.unwrap_or(1)
    }
    pub(super) fn reservation(&self) -> (u64, Option<u32>) {
        let a = &self.agents;
        if a.planner.is_none()
            && a.reviewer.is_none()
            && a.builder.is_none()
            && a.second_reviewer.is_none()
        {
            (0, Some(0))
        } else {
            (self.calls(), self.cost_per_call_micros)
        }
    }
    fn calls(&self) -> u64 {
        self.max_agent_calls.unwrap_or(4)
    }
    fn seconds(&self) -> u64 {
        self.timeout_seconds.unwrap_or(600)
    }
    fn inputs(&self) -> Vec<String> {
        self.editable
            .iter()
            .chain(&self.context)
            .chain(self.pinned_files.keys())
            .cloned()
            .collect()
    }
    fn validate_candidate(
        &self,
        files: &Changes,
        renames: &BTreeMap<String, String>,
    ) -> Result<(), String> {
        if (files.is_empty() && renames.is_empty())
            || files
                .keys()
                .chain(renames.keys())
                .chain(renames.values())
                .any(|name| !self.editable.contains(name))
        {
            return Err("unapproved_change".into());
        }
        let mut seen = std::collections::BTreeSet::new();
        if renames
            .keys()
            .chain(renames.values())
            .any(|name| files.contains_key(name) || !seen.insert(name))
        {
            return Err("overlapping_change".into());
        }
        if files.values().flatten().any(|s| s.contains('\0'))
            || json!(files).to_string().len() > 24 * 1024
        {
            return Err("invalid_change".into());
        }
        Ok(())
    }
}

pub(super) fn definition(home: &Home, name: &str) -> Result<(Spec, String, bool), String> {
    name_of(Some(name))?;
    let path = format!("factory/pipelines/{name}/factory.yaml");
    let (mut spec, mut digest, recipe) = if paths::confined_join(&home.root, Path::new(&path))?
        .try_exists()
        .map_err(super::error)?
    {
        let raw = device_file(home, &path, 64 * 1024).map_err(|_| "pipeline_unavailable")?;
        let file: Document = serde_yaml_ng::from_slice(&raw).map_err(|_| "invalid_pipeline")?;
        if file.api_version != "useless.os/v1alpha1" || file.kind != "SoftwareFactory" {
            return Err("unsupported_pipeline".into());
        }
        (file.spec, evidence::hash(&raw), false)
    } else {
        let (spec, digest) = recipes::compile(home, name)?;
        (spec, digest, true)
    };
    let a = &mut spec.agents;
    if [&a.planner, &a.builder, &a.reviewer, &a.second_reviewer]
        .iter()
        .any(|v| v.as_deref() == Some("auto"))
    {
        let mut roles = json!(a);
        let binding = recipes::select(home, &mut roles, &spec.source.build_name())?;
        *a = serde_json::from_value(roles).map_err(super::error)?;
        digest = evidence::hash(format!("{digest}:{binding}").as_bytes());
    }
    spec.validate()?;
    Ok((spec, digest, recipe))
}

pub(super) fn load(home: &Home, name: &str) -> Result<(Spec, String), String> {
    let (spec, digest, recipe) = definition(home, name)?;
    if recipe && !recipes::active(home, name, &digest) {
        return Err("preparation_required".into());
    }
    Ok((spec, digest))
}

impl Spec {
    pub(super) fn requirements(&self) -> Value {
        json!({"builder":self.agents.builder.is_some(),"planner":self.agents.planner.is_some(),
            "reviewers":usize::from(self.agents.reviewer.is_some())+usize::from(self.agents.second_reviewer.is_some()),
            "attempts":self.attempts(),"calls":self.calls(),"timeout_seconds":self.seconds(),
            "build":self.source.build_name(),"integration_cases":self.integration_cases.len(),
            "mutations":self.mutations.len(),"max_case_ms":self.max_case_ms,"memory":self.use_memory})
    }
}

pub(super) fn discover(home: &Home, bundle: &Bundle) -> Result<Value, String> {
    let c = capacity::current(home);
    // These are routing hints for installed skills, never additional tool rights.
    let mut task_skills = BTreeMap::new();
    if bundle.policy.can_read("skills") && bundle.policy.allows("skill.read") {
        let tasks: BTreeMap<String, Value> = serde_json::from_str(include_str!("../tasks.json"))
            .map_err(|_| "invalid_factory_tasks")?;
        for (name, task) in tasks {
            if let Some(skill) = task["device"].as_str() {
                if crate::skills::find(&bundle.skills, skill).is_some() {
                    task_skills.insert(name, skill.to_owned());
                }
            }
        }
    }
    let mut pipelines = BTreeMap::new();
    let root = paths::confined_join(&home.root, Path::new("factory/pipelines"))?;
    let allowed = |a: &str| c.allows(a).is_ok() && bundle.policy.allows(a);
    if root.is_dir() && (allowed("factory.execute") || allowed("factory.event")) {
        for entry in fs::read_dir(root)
            .map_err(super::error)?
            .flatten()
            .take(128)
        {
            let Some(name) = entry.file_name().to_str().map(String::from) else {
                continue;
            };
            if name_of(Some(&name)).is_err() {
                continue;
            }
            let overview = match load(home, &name) {
                Ok((spec, digest)) => {
                    let agents = c.active("factory-generation") && allowed("mind.ask");
                    let validation = if !agents
                        && (spec.agents.planner.is_some() || spec.agents.reviewer.is_some())
                    {
                        Err("agent_calls_disabled".into())
                    } else {
                        managed::validate_job(home, bundle, Some(&spec.source))
                    };
                    json!({"workflow_sha256":digest,"controls":spec.requirements(),"resumable":spec.resumable && allowed("factory.resume"),"cost_per_call_micros":spec.cost_per_call_micros,"editable":spec.editable,"github":managed::github_path(&spec.source.repo),"build":spec.source.build_name(),"backend":spec.source.backend,"max_attempts":spec.attempts(),"max_agent_calls":spec.calls(),"timeout_seconds":spec.seconds(),
                    "requirements":validation.err(),"builder":agents && spec.agents.builder.is_some(),
                    "planner":agents && spec.agents.planner.is_some(),
                    "reviewer":agents && spec.agents.reviewer.is_some(),
                    "second_reviewer":agents && spec.agents.second_reviewer.is_some(),
                    "min_coverage_percent":spec.min_coverage_percent,
                    "resident_builder":spec.agents.builder.as_deref()==Some("resident"),
                    "resident_checks":spec.agents.planner.as_deref()==Some("resident") || spec.agents.reviewer.as_deref()==Some("resident") || spec.agents.second_reviewer.as_deref()==Some("resident"),
                    "events":if agents && allowed("factory.event"){spec.events.clone()}else{vec![]},
                    "publish":allowed("factory.publish") && spec.publish.as_ref().is_some_and(delivery::authorized)})
                }
                Err(e) if e == "preparation_required" => json!({"requirements":e}),
                Err(_) => json!({"requirements":"invalid_pipeline"}),
            };
            pipelines.insert(name, overview);
        }
    }
    let mut catalog = json!({"tier":c.tier,"backend":c.runtime,"parallel_jobs":c.parallel_jobs,"queue_capacity":c.queue_capacity,
        "limited":c.limited,"task_skills":task_skills,"provenance_public_key":evidence::public_key(home),"pipelines":pipelines,"next":"sandbox.status","native_fallback":false});
    if verification_visible(home, bundle) {
        catalog["verification"] = json!({
            "preflight": "factory.onboard",
            "task": "private-check",
            "isolations": verification_routes(home),
            "submit": "factory.submit",
            "status": "factory.status",
            "request": {"verification": "id", "version": "version", "isolation": "container"},
        });
    }
    let workflows = super::native::discover(home);
    if !workflows.is_empty() {
        catalog["workflows"] = json!(workflows);
    }
    Ok(catalog)
}

fn verification_routes(home: &Home) -> Vec<&'static str> {
    use crate::factory::Isolation;
    let mut routes = vec!["container"];
    for (name, isolation, backend) in [
        ("gvisor", Isolation::Gvisor, "gvisor"),
        ("microvm", Isolation::Microvm, "kata"),
    ] {
        if super::managed::engine_summary(&isolation.scope(home))
            .is_ok_and(|engine| engine["backend"] == backend)
        {
            routes.push(name);
        }
    }
    routes
}

fn verification_visible(home: &Home, bundle: &Bundle) -> bool {
    if !bundle.policy.allows("factory.submit")
        || !bundle.policy.allows("factory.status")
        || !bundle.policy.allows("factory.onboard")
    {
        return false;
    }
    let caller = crate::caller::current_caller().unwrap_or_else(|| "operator".into());
    let dir = home.root.join("factory/verification");
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten().take(32) {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.file_type().is_file() {
            continue;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if meta.permissions().mode() & 0o077 != 0 {
                continue;
            }
        }
        let Ok(raw) = fs::read(&path) else {
            continue;
        };
        let Ok(spec) = serde_json::from_slice::<Value>(&raw) else {
            continue;
        };
        if matches!(
            spec["isolation"].as_str(),
            Some("container" | "gvisor" | "microvm")
        ) && spec["allowed_callers"].as_array().is_some_and(|items| {
            items
                .iter()
                .any(|item| item.as_str() == Some(caller.as_str()))
        }) {
            return true;
        }
    }
    false
}

impl Work {
    pub(super) fn parse(action: &str, raw: &str) -> Result<Self, String> {
        let work: Self = serde_json::from_str(raw).map_err(|_| "invalid_workflow_input")?;
        name_of(Some(&work.pipeline))?;
        if let Some(key) = &work.baseline {
            name_of(Some(key))?;
        }
        if let Some(program) = &work.program {
            name_of(Some(program))?;
        }
        let valid = if action == "factory.event" {
            work.event.as_deref().is_some_and(valid_event)
                && work
                    .signal
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty() && s.len() <= 4096)
                && work.goal.is_empty()
                && work.files.is_empty()
                && work.renames.is_empty()
        } else {
            work.event.is_none()
                && work.signal.is_none()
                && !work.goal.trim().is_empty()
                && work.goal.len() <= 4096
        };
        if !valid {
            return Err("invalid_workflow_input".into());
        }
        Ok(work)
    }

    pub(super) fn validate(&self, home: &Home, bundle: &Bundle) -> Result<(), String> {
        let (spec, hash) = load(home, &self.pipeline)?;
        if self
            .workflow_sha256
            .as_ref()
            .is_some_and(|expected| expected != &hash)
        {
            return Err("workflow_changed".into());
        }
        let action = if let Some(event) = &self.event {
            if !spec.events.contains(event) {
                return Err("event_not_enabled".into());
            }
            "factory.event"
        } else {
            "factory.execute"
        };
        let c = capacity::current(home);
        for tool in [
            action,
            "factory.execute",
            "factory.status",
            "factory.artifacts",
            "factory.build",
            "factory.test",
            "factory.run",
            "sandbox.create",
            "sandbox.remove",
        ] {
            if !bundle.policy.allows(tool) {
                return Err(format!("policy_denied: {tool}"));
            }
            c.allows(tool)?;
        }
        let proposed = !self.files.is_empty() || !self.renames.is_empty();
        if !proposed {
            if spec.agents.builder.is_none() {
                return Err("proposed_files_required".into());
            }
        } else {
            spec.validate_candidate(&self.files, &self.renames)?;
        }
        if !proposed || spec.agents.planner.is_some() || spec.agents.reviewer.is_some() {
            integrations::check_agents(home, bundle)?;
        }
        managed::validate_job(home, bundle, Some(&spec.source))
    }

    pub(super) fn check_recovery(&self, job: &Job, home: &Home) -> Result<(), String> {
        let (spec, hash) = load(home, &self.pipeline)?;
        if !spec.resumable || job.report["workflow_sha256"] != hash {
            return Err("workflow_changed".into());
        }
        Ok(())
    }
    pub(super) fn bind(&self, job: &mut Job, home: &Home) -> Result<(), String> {
        let (spec, hash) = load(home, &self.pipeline)?;
        if self
            .workflow_sha256
            .as_ref()
            .is_some_and(|expected| expected != &hash)
        {
            return Err("workflow_changed".into());
        }
        if self.baseline.is_some() {
            job.report["baseline"] = json!(self.baseline);
        }
        job.report["pipeline"] = json!(self.pipeline);
        job.report["workflow_sha256"] = json!(hash);
        job.report["max_attempts"] = json!(spec.attempts());
        job.report["verification"] = json!("pending");
        let computed = super::now() + spec.seconds() * 1000;
        let deadline = self
            .deadline_ms
            .map(|value| value.min(computed))
            .unwrap_or(computed);
        let deadline = job.report["deadline_ms"]
            .as_u64()
            .map(|existing| existing.min(deadline))
            .unwrap_or(deadline);
        job.report["deadline_ms"] = json!(deadline);
        Ok(())
    }

    pub(super) fn run(
        &self,
        job: &mut Job,
        home: &Home,
        bundle: &Bundle,
        dir: &Path,
    ) -> Result<String, String> {
        let (spec, hash) = load(home, &self.pipeline)?;
        if job.report["workflow_sha256"] != hash {
            return Err("workflow_changed".into());
        }
        let tmp = tempfile::tempdir().map_err(super::error)?;
        let expires_ms = job
            .candidate
            .as_ref()
            .map(|c| c.expires_ms)
            .unwrap_or_else(|| super::now() + spec.seconds() * 1000)
            .min(self.deadline_ms.unwrap_or(u64::MAX));
        let calls = job.report["agent_calls"].as_u64().unwrap_or_default();
        let mut run = Run {
            work: self,
            job,
            home,
            bundle,
            dir,
            spec: &spec,
            start: Instant::now(),
            calls,
            expires_ms,
            executable: vec![],
            archive: &tmp.path().join("source.tar.gz"),
        };
        let result = run.execute();
        if result.is_err() {
            run.job.report["verification"] = json!("incomplete");
        }
        result
    }
}

struct Run<'a> {
    work: &'a Work,
    job: &'a mut Job,
    home: &'a Home,
    bundle: &'a Bundle,
    dir: &'a Path,
    spec: &'a Spec,
    start: Instant,
    calls: u64,
    expires_ms: u64,
    executable: Vec<String>,
    archive: &'a Path,
}

// File-level three-way reconciliation. A deletion is a value too. A changed
// file mode is a conflict even if its contents have not changed.
fn conflicts(
    base: &managed::workspace::Snapshot,
    incoming: &managed::workspace::Snapshot,
    accepted: &Changes,
    executable: &[String],
) -> Vec<String> {
    accepted
        .iter()
        .filter(|(path, value)| {
            let theirs = incoming.files.get(*path);
            let mode = incoming.executable.contains(*path);
            let unchanged =
                theirs == base.files.get(*path) && mode == base.executable.contains(*path);
            let integrated =
                theirs == Some(*value) && (value.is_none() || mode == executable.contains(*path));
            !unchanged && !integrated
        })
        .map(|(path, _)| path.clone())
        .collect()
}

impl Run<'_> {
    fn checkpoint(&self) -> Result<(), String> {
        if super::now() >= self.expires_ms
            || self.start.elapsed() > Duration::from_secs(self.spec.seconds())
        {
            return Err("time_budget_exhausted".into());
        }
        if load(self.home, &self.work.pipeline)?.1 != self.job.report["workflow_sha256"] {
            return Err("workflow_changed".into());
        }
        self.job.checkpoint(self.home, self.bundle)
    }
    fn stage(&mut self, name: &str) -> Result<(), String> {
        self.checkpoint()?;
        self.job.start_stage(name)
    }
    fn ask(&mut self, agent: &str, role: &str, input: &Value) -> Result<Value, String> {
        self.stage(role)?;
        if self.calls >= self.spec.calls() {
            return Err("agent_budget_exhausted".into());
        }
        self.calls += 1;
        self.job.report["agent_calls"] = json!(self.calls);
        // Persist only the selected endpoint name and counts, never the prompt.
        let count = self.job.report["specialists"][agent].as_u64().unwrap_or(0);
        self.job.report["specialists"][agent] = json!(count + 1);
        if let Some(rate) = self.spec.cost_per_call_micros {
            self.job.report["estimated_cost_micros"] = json!(self.calls * u64::from(rate));
        }
        self.job.save()?;
        let remaining = self
            .spec
            .calls()
            .saturating_sub(self.calls.saturating_sub(1));
        let wait = crate::gate::ModelWait {
            deadline_ms: self.job.report["deadline_ms"]
                .as_u64()
                .unwrap_or_else(|| super::now().saturating_add(30_000)),
            pin: self.bundle.model_hash.clone(),
            budget: std::sync::Arc::new(std::sync::atomic::AtomicU32::new(
                remaining.min(u32::MAX as u64) as u32,
            )),
            cancelled: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(
                self.job.cancelled(),
            )),
            home: self.home.clone(),
        };
        let out = crate::gate::with_model_wait(wait, || {
            integrations::ask(self.home, self.bundle, agent, role, input)
        })?;
        if role != "review" || out["approve"] == true {
            self.job.note(role, "completed");
        }
        Ok(out)
    }
    fn fresh(&mut self) -> Result<(), String> {
        self.checkpoint()?;
        self.job.provision(self.home, self.bundle, self.dir, None)?;
        self.checkpoint()
    }
    fn retire(&mut self) -> Result<(), String> {
        self.job.cleanup(self.home, self.bundle, self.dir)?;
        self.job.sandbox.clear();
        self.job.save()
    }
    fn inspect(
        &mut self,
        base: &Changes,
        modes: &[String],
        upstream: Option<managed::workspace::Snapshot>,
    ) -> Result<Sources, String> {
        self.stage("source")?;
        let digest = self
            .spec
            .source
            .snapshot(self.home, self.bundle, self.archive)?;
        if self
            .work
            .source_sha256
            .as_ref()
            .is_some_and(|pin| pin != &digest)
            || self.job.candidate.is_some() && self.job.report["source_sha256"] != digest
        {
            return Err("source_changed".into());
        }
        self.job.report["source_sha256"] = json!(digest);
        self.job.note("source", "pinned");
        self.fresh()?;
        self.stage("inspect")?;
        let env = Workspace::open(self.home, self.dir, &self.job.sandbox, &self.spec.source)?;
        let snapshot = env.prepare(self.archive, &self.spec.inputs(), base, modes)?;
        if let Some(previous) = upstream {
            let paths = conflicts(&previous, &snapshot, base, modes);
            self.job.report["upstream_conflicts"] = json!(paths);
            if !paths.is_empty() {
                return Err("upstream_conflict".into());
            }
            self.job.note("reconcile", "passed");
        }
        self.executable = snapshot.executable;
        let inputs = snapshot.files;
        for (name, digest) in &self.spec.pinned_files {
            if inputs
                .get(name)
                .and_then(Option::as_ref)
                .map(|s| evidence::hash(s.as_bytes()))
                .as_ref()
                != Some(digest)
            {
                return Err("dependency_pin_mismatch".into());
            }
        }
        self.job.note("inspect", "completed");
        if self.spec.reproduce {
            self.stage("reproduce")?;
            env.check("build")?;
            let mut reproduced = false;
            for case in &self.spec.holdouts {
                self.checkpoint()?;
                if !matches_output(&env.evaluate(&case.input)?, &case.expect) {
                    reproduced = true;
                    break;
                }
            }
            if !reproduced {
                return Err("regression_not_reproduced".into());
            }
            self.job.note("reproduce", "confirmed");
        }
        self.retire()?;
        Ok(inputs)
    }

    fn verify(&mut self, changes: &Changes) -> Result<Value, String> {
        // Reconstruct from pinned bytes, not the builder's working directory.
        self.fresh()?;
        self.stage("prepare")?;
        let env = Workspace::open(self.home, self.dir, &self.job.sandbox, &self.spec.source)?;
        env.prepare(self.archive, &[], changes, &self.executable)?;
        self.job.note("prepare", "completed");
        for check in ["build", "test"] {
            self.stage(check)?;
            if let ("test", Some(min)) = (check, self.spec.min_coverage_percent) {
                let percent = env.coverage()?;
                self.job.report["coverage_percent"] = json!(percent);
                if percent < min {
                    return Err("coverage_too_low".into());
                }
            } else {
                env.check(check)?;
            }
            self.job.note(check, "passed");
        }
        self.retire()?;
        // Run scanners against the exact proposed sources, independent of any
        // mutations made by project tests, build scripts or earlier tools.
        for check in &self.spec.checks {
            self.fresh()?;
            self.stage("prepare")?;
            let env = Workspace::open(self.home, self.dir, &self.job.sandbox, &self.spec.source)?;
            env.prepare(self.archive, &[], changes, &self.executable)?;
            self.job.note("prepare", "completed");
            self.stage(check)?;
            env.check(check)?;
            self.job.note(check, "passed");
            self.retire()?;
        }
        // Project tests cannot persist edits into the independent acceptance run.
        // Expectations are compared in the service, never sent to the sandbox.
        self.fresh()?;
        self.stage("holdout")?;
        let env = Workspace::open(self.home, self.dir, &self.job.sandbox, &self.spec.source)?;
        env.prepare(self.archive, &[], changes, &self.executable)?;
        let env = if let Some(program) = &self.work.program {
            env.release_inputs(self.dir, program, false)
        } else {
            env
        };
        let mut inventory = env.inventory(false)?;
        self.checkpoint()?;
        env.check("build")?;
        inventory["output"] = env.inventory(true)?;
        let mut worst = 0;
        for (index, case) in self
            .spec
            .holdouts
            .iter()
            .chain(&self.spec.integration_cases)
            .enumerate()
        {
            if index == self.spec.holdouts.len() {
                self.job.note("holdout", "passed");
                self.stage("integration")?;
            }
            self.checkpoint()?;
            let start = Instant::now();
            if !matches_output(&env.evaluate(&case.input)?, &case.expect) {
                return Err(if index < self.spec.holdouts.len() {
                    "holdout_failed"
                } else {
                    "integration_failed"
                }
                .into());
            }
            worst = worst.max(start.elapsed().as_millis() as u64);
            if self.spec.max_case_ms.is_some_and(|n| worst > n) {
                return Err("performance_regression".into());
            }
        }
        self.job.note(
            if self.spec.integration_cases.is_empty() {
                "holdout"
            } else {
                "integration"
            },
            "passed",
        );
        self.retire()?;
        for m in &self.spec.mutations {
            let mut mutant = changes.clone();
            let file = mutant
                .get_mut(&m.path)
                .and_then(Option::as_mut)
                .ok_or("mutation_target_missing")?;
            if file.matches(&m.find).count() != 1 {
                return Err("mutation_target_ambiguous".into());
            }
            *file = file.replacen(&m.find, &m.replace, 1);
            self.fresh()?;
            self.stage("mutation")?;
            let env = Workspace::open(self.home, self.dir, &self.job.sandbox, &self.spec.source)?;
            env.prepare(self.archive, &[], &mutant, &self.executable)?;
            env.check("build")?;
            let mut killed = false;
            for case in self
                .spec
                .holdouts
                .iter()
                .chain(&self.spec.integration_cases)
            {
                self.checkpoint()?;
                if !matches_output(&env.evaluate(&case.input)?, &case.expect) {
                    killed = true;
                    break;
                }
            }
            if !killed {
                return Err("mutation_survived".into());
            }
            self.job.note("mutation", "passed");
            self.retire()?;
        }
        self.job.report["quality"] = json!({"slowest_case_ms":worst,"limit_ms":self.spec.max_case_ms,"integration_passed":self.spec.integration_cases.len(),"mutations_killed":self.spec.mutations.len()});
        Ok(inventory)
    }

    fn execute(&mut self) -> Result<String, String> {
        let mut inherited = Changes::new();
        let mut modes = vec![];
        let mut upstream = None;
        if let Some(parent) = &self.work.baseline {
            let previous = Job::inspect(&paths::confined_join(
                self.dir,
                Path::new(&format!("jobs/{parent}.json")),
            )?)?;
            let old = evidence::verified(self.home, &previous)?;
            evidence::check_publication(self.home, self.bundle, &old)?;
            if previous.report["pipeline"] != self.work.pipeline
                || self.work.source_sha256.is_none()
            {
                return Err("baseline_changed".into());
            }
            self.spec.validate_candidate(&old.files, &BTreeMap::new())?;
            if previous.report["workflow_sha256"] != self.job.report["workflow_sha256"] {
                let descriptor = old.snapshot()?;
                let program = descriptor["program"].as_str().ok_or("snapshot_missing")?;
                super::controller::authorize_reconciliation(
                    self.home,
                    self.dir,
                    program,
                    &self.work.pipeline,
                    &previous,
                    self.work.isolation,
                )?;
                let (prior, archive) =
                    super::snapshots::open(self.dir, program, &descriptor, &previous)?;
                if prior.source.repo != self.spec.source.repo
                    || prior.source.subdir != self.spec.source.subdir
                    || prior.source.build_name() != self.spec.source.build_name()
                    || prior.source.backend != self.spec.source.backend
                {
                    return Err("upstream_project_changed".into());
                }
                prior.source.validate_saved(self.home, self.bundle)?;
                self.fresh()?;
                self.stage("reconcile")?;
                let env = Workspace::open(self.home, self.dir, &self.job.sandbox, &prior.source)?;
                upstream = Some(env.prepare(
                    &archive,
                    &old.files.keys().cloned().collect::<Vec<_>>(),
                    &Changes::new(),
                    &[],
                )?);
                self.retire()?;
            } else if previous.report["source_sha256"] != json!(self.work.source_sha256) {
                return Err("baseline_changed".into());
            }
            inherited = old.files;
            modes = old.executable;
        }
        let original = self.inspect(&inherited, &modes, upstream)?;
        self.executable.extend(modes);
        self.executable.sort();
        self.executable.dedup();
        let mut inputs = original.clone();
        inputs.extend(inherited.clone());
        let memory = if self.spec.use_memory
            && super::controller::guard(self.home, self.bundle, "factory.memory").is_ok()
        {
            super::controller::memory(self.dir, &self.work.pipeline)?
        } else {
            Value::Null
        };
        let task = json!({"memory":memory,"goal":self.work.goal,"event":self.work.event,"signal":self.work.signal,"source":inputs,"editable":self.spec.editable});
        let plan = if self.job.candidate.is_some() {
            self.job.report["plan"].clone()
        } else if let Some(agent) = &self.spec.agents.planner {
            let result = self.ask(agent, "plan", &task)?;
            let plan = result["plan"]
                .as_str()
                .filter(|s| !s.trim().is_empty() && s.len() <= 4096)
                .ok_or("plan_required")?;
            self.job.report["plan"] = json!(plan);
            json!(plan)
        } else {
            Value::Null
        };
        let mut files = self.work.files.clone();
        let mut renames = self.work.renames.clone();
        let original_modes = self.executable.clone();
        let mut failed = Value::Null;
        let first = self.job.report["attempt"].as_u64().unwrap_or(1);
        for attempt in first..=self.spec.attempts() {
            self.job.report["attempt"] = json!(attempt);
            self.job.report["review_votes"] = Value::Null;
            self.job.report["quality"] = Value::Null;
            self.job.report["coverage_percent"] = Value::Null;
            self.executable = original_modes.clone();
            if let Some(candidate) = &self.job.candidate {
                files = candidate.files.clone();
                renames.clear();
                self.executable = candidate.executable.clone();
            } else if (files.is_empty() && renames.is_empty()) || attempt > 1 {
                let builder = self
                    .spec
                    .agents
                    .builder
                    .as_deref()
                    .ok_or("builder_required")?;
                let prompt = json!({"task":task,"plan":plan,"previous":files,"failed":failed});
                let output = self.ask(builder, "implement", &prompt)?;
                files = serde_json::from_value(output.get("files").cloned().unwrap_or(json!({})))
                    .map_err(|_| "invalid_change")?;
                renames =
                    serde_json::from_value(output.get("renames").cloned().unwrap_or(json!({})))
                        .map_err(|_| "invalid_change")?;
            }
            self.spec.validate_candidate(&files, &renames)?;
            for (old, new) in &renames {
                let content = inputs
                    .get(old)
                    .and_then(Option::as_ref)
                    .ok_or("rename_source_missing")?;
                if inputs.get(new).is_none_or(Option::is_some) {
                    return Err("rename_target_exists".into());
                }
                if original_modes.contains(old) {
                    self.executable.push(new.clone());
                }
                files.insert(new.clone(), Some(content.clone()));
                files.insert(old.clone(), None);
            }
            if files.iter().any(|(name, value)| {
                value.is_none() && inputs.get(name).is_none_or(Option::is_none)
            }) {
                return Err("delete_source_missing".into());
            }
            files.retain(|name, text| inputs.get(name) != Some(text));
            if files.is_empty() {
                return Err("empty_change".into());
            }
            self.spec.validate_candidate(&files, &BTreeMap::new())?;
            if self.spec.resumable {
                self.job.candidate = Some(Candidate {
                    work: self.work.clone(),
                    files: files.clone(),
                    executable: self.executable.clone(),
                    profile: self.job.profile.clone(),
                    expires_ms: self.expires_ms,
                });
                self.job.save()?;
            }
            // Artifacts are always self-contained against the approved archive.
            let mut combined = inherited.clone();
            combined.extend(files.clone());
            combined.retain(|path, value| original.get(path) != Some(value));
            if combined.is_empty() {
                return Err("empty_change".into());
            }
            self.spec.validate_candidate(&combined, &BTreeMap::new())?;
            let verified = self.verify(&combined);
            // A reviewer call, correction or signature must never be replayed.
            if self.job.candidate.take().is_some() {
                self.job.save()?;
            }
            let outcome = verified.and_then(|inventory| {
                let mut votes = Vec::new();
                for agent in [
                    &self.spec.agents.reviewer,
                    &self.spec.agents.second_reviewer,
                ]
                .into_iter()
                .flatten()
                {
                    let answer = self.ask(
                        agent,
                        "review",
                        &json!({"task":task,"proposed":files,"plan":plan}),
                    )?;
                    let approved = answer["approve"] == true;
                    votes.push(approved);
                    if !approved {
                        self.job.note("review", "rejected");
                    }
                    self.job.report["review_votes"] = json!(votes);
                }
                if votes.contains(&false) {
                    return Err("review_failed".into());
                }
                Ok(inventory)
            });
            match outcome {
                Ok(inventory) => {
                    self.stage("attest")?;
                    let change = evidence::Change {
                        inputs: &original,
                        files: &combined,
                        snapshot: if let Some(program) = &self.work.program {
                            super::snapshots::store(
                                self.home,
                                self.dir,
                                self.spec,
                                self.archive,
                                program,
                                self.job,
                            )?
                        } else {
                            Value::Null
                        },
                        executable: &self.executable,
                        inventory,
                    };
                    evidence::store(self.home, self.bundle, self.job, self.spec, change)?;
                    self.job.report["verification"] = json!("passed");
                    self.job.note("attest", "signed");
                    return Ok("verified".into());
                }
                Err(reason)
                    if matches!(
                        reason.as_str(),
                        "verification_failed"
                            | "coverage_too_low"
                            | "holdout_failed"
                            | "integration_failed"
                            | "performance_regression"
                            | "mutation_survived"
                            | "review_failed"
                            | "worker_execution_failed"
                    ) && attempt < self.spec.attempts()
                        && self.spec.agents.builder.is_some() =>
                {
                    let stage = self.job.report["stage"]
                        .as_str()
                        .unwrap_or("verify")
                        .to_owned();
                    self.job.note(&stage, "failed");
                    failed = json!({"stage":stage,"reason":reason});
                    self.retire()?;
                }
                Err(reason) => return Err(reason),
            }
        }
        Err("attempt_limit".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconciliation_keeps_compatible_changes_and_blocks_overlaps() {
        let snap = |before: &str| managed::workspace::Snapshot {
            files: BTreeMap::from([
                ("worker.py".into(), Some(before.to_string())),
                ("deleted".into(), None),
            ]),
            executable: vec![],
        };
        let original = snap("base");
        let accepted = BTreeMap::from([
            ("worker.py".into(), Some("ours".to_string())),
            ("deleted".into(), None),
        ]);
        assert!(conflicts(&original, &snap("base"), &accepted, &[]).is_empty());
        assert!(conflicts(&original, &snap("ours"), &accepted, &[]).is_empty());
        assert_eq!(
            conflicts(&original, &snap("theirs"), &accepted, &[]),
            ["worker.py"]
        );
        let mut incoming = snap("base");
        incoming.executable.push("worker.py".into());
        assert_eq!(
            conflicts(&original, &incoming, &accepted, &[]),
            ["worker.py"]
        );
    }
    #[test]
    fn workflow_definition_is_operator_owned_and_bounded() {
        let temp = tempfile::tempdir().unwrap();
        let home = Home::new(temp.path());
        let path = home.root.join("factory/pipelines/refunds/factory.yaml");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let sample = include_str!("../../../examples/factory/factory.yaml")
            .replace("<full lowercase revision>", &"a".repeat(40));
        let valid = |yaml: &str| {
            fs::write(&path, yaml).unwrap();
            load(&home, "refunds").is_ok()
        };
        assert!(valid(&sample));
        assert!(valid(&format!("{sample}  minCoveragePercent: 90\n  agents: {{reviewer: reviewer, secondReviewer: audit}}\n")));
        assert!(!valid(&format!(
            "{}  minCoveragePercent: 90\n",
            sample.replace("build: python", "build: rust")
        )));
        for field in [
            "  run: python\n",
            "  checks: [shell]\n",
            "  maxCaseMs: 0\n",
            "  integrationCases: [{input: bad}]\n",
            "  mutations: [{path: test_worker.py, find: a, replace: b}]\n",
            "  mutations: [{path: worker.py, find: a, replace: a}]\n",
            "  minCoveragePercent: 101\n",
            "  agents: {secondReviewer: audit}\n",
            "  agents: {reviewer: audit, secondReviewer: audit}\n",
            "  events: [alert]\n",
            "  pinnedFiles: {worker.py: invalid}\n",
        ] {
            assert!(!valid(&format!("{sample}{field}")));
        }
        for (before, after) in [
            ("worker.py", "../worker.py"),
            ("maxAttempts: 2", "maxAttempts: 4"),
            ("holdouts:", "skipped:"),
            ("timeoutSeconds: 600", "timeoutSeconds: 0"),
        ] {
            assert!(!valid(&sample.replace(before, after)));
        }
        let work = Work::parse(
            "factory.execute",
            &json!({"pipeline":"refunds","goal":"repair","workflow_sha256":"a".repeat(64)})
                .to_string(),
        )
        .unwrap();
        fs::write(&path, &sample).unwrap();
        let mut job = super::super::tests::record(temp.path().join("test-job"));
        assert_eq!(work.bind(&mut job, &home).unwrap_err(), "workflow_changed");
        let event = r#"{"event":"alert","pipeline":"refunds","signal":"sales mismatch"}"#;
        assert!(Work::parse("factory.event", event).is_ok());
        assert!(Work::parse("factory.execute", event).is_err());
        for data in [
            r#"{"pipeline":"refunds","goal":"run","maxAttempts":7}"#,
            r#"{"pipeline":"../anything","goal":"run"}"#,
        ] {
            assert!(Work::parse("factory.execute", data).is_err());
        }
    }
}
