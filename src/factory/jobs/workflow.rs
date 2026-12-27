//! Device-owned pipelines. The caller supplies an objective or candidate,
//! never the checks, agent endpoints, publication target or retry budget.
use super::{delivery, evidence, integrations, managed, matches_output, name_of, Job};
use crate::{bundle::Bundle, caller, capacity, paths, state::Home};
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
    #[serde(default)]
    goal: String,
    #[serde(default)]
    files: Changes,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    renames: BTreeMap<String, String>,
    event: Option<String>,
    signal: Option<String>,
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

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Agents {
    planner: Option<String>,
    builder: Option<String>,
    reviewer: Option<String>,
    #[serde(rename = "secondReviewer")]
    second_reviewer: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    input: String,
    expect: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Spec {
    pub source: managed::Project,
    editable: Vec<String>,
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
            || self.holdouts.is_empty()
            || self.holdouts.len() > 12
            || self
                .holdouts
                .iter()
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

pub(super) fn load(home: &Home, name: &str) -> Result<(Spec, String), String> {
    name_of(Some(name))?;
    let raw = device_file(
        home,
        &format!("factory/pipelines/{name}/factory.yaml"),
        64 * 1024,
    )
    .map_err(|_| "pipeline_unavailable")?;
    let file: Document = serde_yaml_ng::from_slice(&raw).map_err(|_| "invalid_pipeline")?;
    if file.api_version != "useless.os/v1alpha1" || file.kind != "SoftwareFactory" {
        return Err("unsupported_pipeline".into());
    }
    file.spec.validate()?;
    Ok((file.spec, evidence::hash(&raw)))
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
                    json!({"workflow_sha256":digest,"resumable":spec.resumable && allowed("factory.resume"),"cost_per_call_micros":spec.cost_per_call_micros,"editable":spec.editable,"github":managed::github_path(&spec.source.repo),"build":spec.source.build_name(),"backend":spec.source.backend,"max_attempts":spec.attempts(),"max_agent_calls":spec.calls(),"timeout_seconds":spec.seconds(),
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
                Err(_) => json!({"requirements":"invalid_pipeline"}),
            };
            pipelines.insert(name, overview);
        }
    }
    Ok(
        json!({"tier":c.tier,"backend":c.runtime,"parallel_jobs":c.parallel_jobs,"queue_capacity":c.queue_capacity,
        "limited":c.limited,"task_skills":task_skills,"provenance_public_key":evidence::public_key(home),"pipelines":pipelines,"next":"sandbox.status","native_fallback":false}),
    )
}

impl Work {
    pub(super) fn parse(action: &str, raw: &str) -> Result<Self, String> {
        let work: Self = serde_json::from_str(raw).map_err(|_| "invalid_workflow_input")?;
        name_of(Some(&work.pipeline))?;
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
        let (spec, _) = load(home, &self.pipeline)?;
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
        job.report["pipeline"] = json!(self.pipeline);
        job.report["workflow_sha256"] = json!(hash);
        job.report["max_attempts"] = json!(spec.attempts());
        job.report["verification"] = json!("pending");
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
            .unwrap_or_else(|| super::now() + spec.seconds() * 1000);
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
        if let Some(rate) = self.spec.cost_per_call_micros {
            self.job.report["estimated_cost_micros"] = json!(self.calls * u64::from(rate));
        }
        self.job.save()?;
        let out = integrations::ask(self.home, self.bundle, agent, role, input)?;
        if role != "review" || out["approve"] == true {
            self.job.note(role, "completed");
        }
        Ok(out)
    }
    fn fresh(&mut self) -> Result<(), String> {
        self.stage("sandbox.create")?;
        self.job.sandbox = caller::new_id("uos-job");
        self.job.save()?;
        let result =
            managed::create_for_job(self.home, self.dir, &self.job.sandbox, &self.job.profile)?;
        if result["status"] != "created" {
            return Err("sandbox_provisioning_failed".into());
        }
        self.job.note("sandbox.create", "created");
        Ok(())
    }
    fn retire(&mut self) -> Result<(), String> {
        self.job.cleanup(self.home, self.bundle, self.dir)?;
        self.job.sandbox.clear();
        self.job.save()
    }
    fn inspect(&mut self) -> Result<Sources, String> {
        self.stage("source")?;
        let digest = self
            .spec
            .source
            .snapshot(self.home, self.bundle, self.archive)?;
        if self.job.candidate.is_some() && self.job.report["source_sha256"] != digest {
            return Err("source_changed".into());
        }
        self.job.report["source_sha256"] = json!(digest);
        self.job.note("source", "pinned");
        self.fresh()?;
        self.stage("inspect")?;
        let env = Workspace::open(self.home, self.dir, &self.job.sandbox, &self.spec.source)?;
        let snapshot = env.prepare(self.archive, &self.spec.inputs(), &Changes::new(), &[])?;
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
        let mut inventory = env.inventory(false)?;
        self.checkpoint()?;
        env.check("build")?;
        inventory["output"] = env.inventory(true)?;
        for case in &self.spec.holdouts {
            self.checkpoint()?;
            if !matches_output(&env.evaluate(&case.input)?, &case.expect) {
                return Err("holdout_failed".into());
            }
        }
        self.job.note("holdout", "passed");
        self.retire()?;
        Ok(inventory)
    }

    fn execute(&mut self) -> Result<String, String> {
        let inputs = self.inspect()?;
        let task = json!({"goal":self.work.goal,"event":self.work.event,"signal":self.work.signal,"source":inputs,"editable":self.spec.editable});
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
            let verified = self.verify(&files);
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
                        inputs: &inputs,
                        files: &files,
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
