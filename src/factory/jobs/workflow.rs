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

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Work {
    pipeline: String,
    #[serde(default)]
    goal: String,
    #[serde(default)]
    files: Changes,
    event: Option<String>,
    signal: Option<String>,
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
    #[serde(default)]
    reproduce: bool,
    #[serde(default)]
    agents: Agents,
    #[serde(default)]
    events: Vec<String>,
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
    fn validate_candidate(&self, files: &Changes) -> Result<(), String> {
        if files.is_empty() || files.keys().any(|name| !self.editable.contains(name)) {
            return Err("unapproved_change".into());
        }
        if files.values().any(|s| s.contains('\0')) || json!(files).to_string().len() > 24 * 1024 {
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
                Ok((spec, _)) => {
                    let agents = c.active("factory-generation") && allowed("mind.ask");
                    let validation = if !agents
                        && (spec.agents.planner.is_some() || spec.agents.reviewer.is_some())
                    {
                        Err("agent_calls_disabled".into())
                    } else {
                        managed::validate_job(home, bundle, Some(&spec.source))
                    };
                    json!({"editable":spec.editable,"max_attempts":spec.attempts(),"max_agent_calls":spec.calls(),"timeout_seconds":spec.seconds(),
                    "requirements":validation.err(),"builder":agents && spec.agents.builder.is_some(),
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
        "limited":c.limited,"pipelines":pipelines,"next":"sandbox.status","native_fallback":false}),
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
        if self.files.is_empty() {
            if spec.agents.builder.is_none() {
                return Err("proposed_files_required".into());
            }
        } else {
            spec.validate_candidate(&self.files)?;
        }
        if self.files.is_empty() || spec.agents.planner.is_some() || spec.agents.reviewer.is_some()
        {
            integrations::check_agents(home, bundle)?;
        }
        managed::validate_job(home, bundle, Some(&spec.source))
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
        let mut run = Run {
            work: self,
            job,
            home,
            bundle,
            dir,
            spec: &spec,
            start: Instant::now(),
            calls: 0,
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
    archive: &'a Path,
}

impl Run<'_> {
    fn checkpoint(&self) -> Result<(), String> {
        if self.start.elapsed() > Duration::from_secs(self.spec.seconds()) {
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
        self.job.report["source_sha256"] = json!(digest);
        self.job.note("source", "pinned");
        self.fresh()?;
        self.stage("inspect")?;
        let env = Workspace::open(self.home, self.dir, &self.job.sandbox, &self.spec.source)?;
        let inputs = env.prepare(self.archive, &self.spec.inputs(), &Changes::new())?;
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

    fn verify(&mut self, changes: &Changes) -> Result<(), String> {
        // Reconstruct from pinned bytes, not the builder's working directory.
        self.fresh()?;
        self.stage("prepare")?;
        let env = Workspace::open(self.home, self.dir, &self.job.sandbox, &self.spec.source)?;
        env.prepare(self.archive, &[], changes)?;
        self.job.note("prepare", "completed");
        for check in ["build", "test"] {
            self.stage(check)?;
            env.check(check)?;
            self.job.note(check, "passed");
        }
        self.retire()?;
        // Run scanners against the exact proposed sources, independent of any
        // mutations made by project tests, build scripts or earlier tools.
        for check in &self.spec.checks {
            self.fresh()?;
            self.stage("prepare")?;
            let env = Workspace::open(self.home, self.dir, &self.job.sandbox, &self.spec.source)?;
            env.prepare(self.archive, &[], changes)?;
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
        env.prepare(self.archive, &[], changes)?;
        self.checkpoint()?;
        env.check("build")?;
        for case in &self.spec.holdouts {
            self.checkpoint()?;
            if !matches_output(&env.evaluate(&case.input)?, &case.expect) {
                return Err("holdout_failed".into());
            }
        }
        self.job.note("holdout", "passed");
        self.retire()
    }

    fn execute(&mut self) -> Result<String, String> {
        let inputs = self.inspect()?;
        let task = json!({"goal":self.work.goal,"event":self.work.event,"signal":self.work.signal,"source":inputs,"editable":self.spec.editable});
        let plan = if let Some(agent) = &self.spec.agents.planner {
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
        let mut failed = Value::Null;
        for attempt in 1..=self.spec.attempts() {
            self.job.report["attempt"] = json!(attempt);
            if files.is_empty() || attempt > 1 {
                let builder = self
                    .spec
                    .agents
                    .builder
                    .as_deref()
                    .ok_or("builder_required")?;
                let prompt = json!({"task":task,"plan":plan,"previous":files,"failed":failed});
                let output = self.ask(builder, "implement", &prompt)?;
                files = serde_json::from_value(output["files"].clone())
                    .map_err(|_| "invalid_change")?;
            }
            self.spec.validate_candidate(&files)?;
            files.retain(|name, text| inputs.get(name).and_then(Option::as_ref) != Some(text));
            if files.is_empty() {
                return Err("empty_change".into());
            }
            let outcome = self.verify(&files).and_then(|_| {
                if let Some(agent) = &self.spec.agents.reviewer {
                    let answer = self.ask(
                        agent,
                        "review",
                        &json!({"task":task,"proposed":files,"plan":plan}),
                    )?;
                    if answer["approve"] != true {
                        return Err("review_failed".into());
                    }
                }
                Ok(())
            });
            match outcome {
                Ok(()) => {
                    self.stage("attest")?;
                    evidence::store(self.home, self.bundle, self.job, self.spec, &inputs, &files)?;
                    self.job.report["verification"] = json!("passed");
                    self.job.note("attest", "signed");
                    return Ok("verified".into());
                }
                Err(reason)
                    if matches!(
                        reason.as_str(),
                        "verification_failed"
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
        for field in [
            "  run: python\n",
            "  checks: [shell]\n",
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
