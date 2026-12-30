//! Each attempt owns a fresh sandbox unless explicitly joining a bounded inline session. Job records live
//! under the caller's registration directory, outside the writable workspace.
//! Only opt-in workflow candidates survive interruption for explicit re-verification.
mod analytics;
pub(in crate::factory) mod controller;
mod delivery;
mod evidence;
mod integrations;
pub(in crate::factory) mod metrics;
pub(super) mod monitor;
mod native;
mod onboard;
mod recipes;
mod replay;
pub(in crate::factory) mod snapshots;
mod targets;
pub(super) mod telemetry;
mod verification;
mod workflow;
use super::{error, managed, name_of, solve::Goal, step};
use crate::{bundle::Bundle, caller, context::Origin, paths, state::Home};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const QUEUE_TIMEOUT: Duration = Duration::from_secs(600);

fn queue_decision(
    elapsed: Duration,
    limit: Duration,
    cancelled: bool,
    authorized: bool,
    runtime_ok: bool,
    deadline_passed: bool,
) -> Option<&'static str> {
    if cancelled {
        return Some("cancelled");
    }
    if !authorized {
        return Some("feature_disabled");
    }
    if !runtime_ok {
        return Some("runtime_changed");
    }
    if deadline_passed {
        return Some("job_deadline");
    }
    if elapsed > limit {
        return Some("queue_timeout");
    }
    None
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Submission {
    #[serde(default, skip_serializing_if = "crate::factory::Isolation::is_default")]
    pub(super) isolation: crate::factory::Isolation,
    source: managed::Project,
    #[serde(default)]
    task: String,
    expect: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    test_only: bool,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Python {
    #[serde(default, skip_serializing_if = "crate::factory::Isolation::is_default")]
    pub(super) isolation: crate::factory::Isolation,
    pub python: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) session: Option<managed::session::Session>,
    #[serde(default)]
    pub input: String,
    pub tests: Option<String>,
    pub expect: Option<String>,
}
#[derive(Serialize)]
enum Request {
    Replay(replay::Invocation),
    Workflow(Box<workflow::Work>),
    Solve(Goal),
    Prepare(managed::Inspection),
    Project(Submission),
    Check(verification::RequestRef),
    Python(managed::Inline),
}
impl Request {
    fn parse(action: &str, text: &str) -> Result<Self, String> {
        match action {
            "factory.execute" | "factory.event" => workflow::Work::parse(action, text)
                .map(Box::new)
                .map(Self::Workflow),
            "factory.replay" => serde_json::from_str(text)
                .map(Self::Replay)
                .map_err(|_| "invalid_replay".into()),
            "factory.solve" => Goal::parse(text).map(Self::Solve),
            "factory.prepare" => serde_json::from_str(text).map(Self::Prepare).map_err(|_| {
                "provide repo, revision and optional build, subdir and isolation".into()
            }),
            "factory.submit" => {
                if let Ok(value) = serde_json::from_str::<Value>(text) {
                    if value.get("verification").is_some() {
                        if value.get("source").is_some()
                            || value.get("task").is_some()
                            || value.get("test_only").is_some()
                            || value.get("expect").is_some()
                        {
                            return Err("invalid_verification".into());
                        }
                        return verification::parse_request(text).map(Self::Check);
                    }
                }
                let req: Submission = serde_json::from_str(text)
                    .map_err(|_| "provide source, task and optional expect")?;
                if req.test_only && (!req.task.is_empty() || req.expect.is_some()) {
                    return Err("test_only_has_no_worker_input".into());
                }
                if !req.test_only && req.task.trim().is_empty() {
                    return Err("task_required".into());
                }
                Ok(Self::Project(req))
            }
            "sandbox.run" => {
                let req: managed::Inline = serde_json::from_str(text).map_err(|_| {
                    "provide python or language and code, with optional input, tests and expect"
                })?;
                if req.source().trim().is_empty()
                    || req.tests().is_some_and(|t| t.trim().is_empty())
                {
                    return Err("empty_python_source".into());
                }
                Ok(Self::Python(req))
            }
            _ => Err("unknown_job_action".into()),
        }
    }
    fn session(&self) -> Option<&managed::session::Session> {
        if let Self::Python(p) = self {
            p.session()
        } else {
            None
        }
    }
    fn isolation(&self) -> crate::factory::Isolation {
        match self {
            Self::Replay(r) => r.isolation,
            Self::Workflow(work) => work.isolation,
            Self::Solve(goal) => goal.isolation,
            Self::Python(code) => code.isolation(),
            Self::Prepare(req) => req.isolation,
            Self::Project(project) => project.isolation,
            Self::Check(request) => request.isolation(),
        }
    }
    fn fingerprint(&self) -> Result<String, String> {
        Ok(hex::encode(Sha256::digest(
            serde_json::to_vec(self).map_err(error)?,
        )))
    }
    fn validate(&self, home: &Home, bundle: &Bundle) -> Result<(), String> {
        let project;
        let (action, source) = match self {
            Self::Prepare(req) => {
                project = req.project(home)?;
                ("factory.prepare", Some(&project))
            }
            Self::Replay(r) => return r.validate(home, bundle),
            Self::Workflow(work) => return work.validate(home, bundle),
            Self::Check(request) => {
                verification::load(home, request, None)?;
                ("factory.submit", None)
            }
            Self::Solve(_) => ("factory.solve", None),
            Self::Project(job) => ("factory.submit", Some(&job.source)),
            Self::Python(_) => ("sandbox.run", None),
        };
        let mut required = vec![action, "factory.status", "sandbox.create", "sandbox.remove"];
        if matches!(self, Self::Solve(_)) {
            required.extend(["sandbox.run", "mind.ask"]);
        }
        if matches!(self, Self::Prepare(_)) {
            required.push("factory.build");
        } else if matches!(self,Self::Project(job) if job.test_only) {
            required.extend(["factory.build", "factory.test"]);
        } else if source.is_some() {
            required.extend([
                "factory.build",
                "factory.test",
                "factory.install",
                "factory.run",
                "factory.remove",
            ]);
        }
        for tool in required {
            if !bundle.policy.allows(tool) {
                return Err(format!("policy_denied: {tool}"));
            }
            crate::capacity::allows(home, tool)?;
        }
        if matches!(self, Self::Solve(_)) {
            Goal::ready(home, bundle)?;
        }
        if let Self::Python(code) = self {
            return code.validate(home);
        }
        if matches!(self, Self::Check(_)) {
            return managed::profile(home).and_then(|(backend, _)| {
                if matches!(
                    backend,
                    managed::Backend::Docker | managed::Backend::Kata | managed::Backend::Gvisor
                ) {
                    Ok(())
                } else {
                    Err("invalid_verification".into())
                }
            });
        }
        managed::validate_job(home, bundle, source)
    }
    fn expected(&self) -> Option<&str> {
        match self {
            Self::Replay(r) => r.expect.as_deref(),
            Self::Prepare(_) => Some("ready"),
            Self::Workflow(_) => Some("verified"),
            Self::Solve(g) => Some(&g.expect),
            Self::Project(p) if p.test_only => Some("passed"),
            Self::Project(p) => p.expect.as_deref(),
            Self::Check(_) => Some("pass"),
            Self::Python(p) => p.expected(),
        }
    }
}

pub(super) fn reserved(name: &str) -> bool {
    name.strip_prefix("uos-job-")
        .is_some_and(|id| id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn retryable_start(reason: &str) -> bool {
    matches!(
        reason,
        "docker_unavailable"
            | "gateway_unavailable"
            | "provisioning_failed"
            | "provisioning_timeout"
            | "sandbox_not_ready"
            | "sandbox_missing"
    )
}

fn matches_output(output: &str, expected: &str) -> bool {
    output.trim_end_matches(['\r', '\n']) == expected
}

pub(super) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn lease(path: &Path) -> Result<Option<fs::File>, String> {
    let lock = paths::open_append(
        path.parent().ok_or("missing job directory")?,
        Path::new(path.file_name().ok_or("missing lock name")?),
    )?;
    match lock.try_lock() {
        Ok(()) => Ok(Some(lock)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(err) => Err(error(err)),
    }
}

// A caller can hold one build and one isolated replay concurrently. Both
// consume device slots and honor the exclusive manual lifecycle barrier.
#[cfg(test)]
fn worker(home: &Home, dir: &Path, parallel: usize) -> Result<Option<[fs::File; 3]>, String> {
    worker_lane(home, dir, parallel, false)
}
fn worker_lane(
    home: &Home,
    dir: &Path,
    parallel: usize,
    serving: bool,
) -> Result<Option<[fs::File; 3]>, String> {
    let shared = paths::open_append(&home.root, Path::new("factory.lock"))?;
    match shared.try_lock_shared() {
        Ok(()) => (),
        Err(fs::TryLockError::WouldBlock) => return Ok(None),
        Err(err) => return Err(error(err)),
    }
    let Some(scope) = lease(&dir.join(if serving {
        "serving.lock"
    } else {
        "runner.lock"
    }))?
    else {
        return Ok(None);
    };
    let slot = |i| lease(&home.root.join(format!("factory-worker-{i}.lock")));
    // Drain higher numbered slots before admitting work after a downsize.
    for i in parallel..4 {
        if slot(i)?.is_none() {
            return Ok(None);
        }
    }
    for i in 0..parallel {
        if let Some(slot) = slot(i)? {
            return Ok(Some([shared, scope, slot]));
        }
    }
    Ok(None)
}

#[derive(Serialize, Deserialize)]
struct Job {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    candidate: Option<workflow::Candidate>,
    fingerprint: String,
    sandbox: String,
    report: Value,
    #[serde(skip)]
    path: PathBuf,
    #[serde(skip)]
    profile: String,
}
impl Job {
    fn read(path: &Path) -> Result<Self, String> {
        let bytes = fs::read(path).map_err(|_| "job_not_found")?;
        let mut job: Self = serde_json::from_slice(&bytes).map_err(|_| "invalid_job_record")?;
        job.path = path.to_owned();
        Ok(job)
    }
    fn save(&self) -> Result<(), String> {
        crate::state::write_private(&self.path, &serde_json::to_string(self).map_err(error)?)
            .map_err(error)
    }
    fn active(&self) -> bool {
        matches!(self.report["status"].as_str(), Some("queued" | "running"))
    }
    fn inspect(path: &Path) -> Result<Self, String> {
        let mut job = Self::read(path)?;
        if job.active() {
            if let Some(_lock) = lease(&path.with_extension("lease"))? {
                job = Self::read(path)?;
                if job.active() {
                    job.report["interrupted_ms"] = json!(now());
                    job.report["status"] = json!("interrupted");
                    job.report["cleanup"] = json!("unknown");
                    job.report["resumable"] = json!(job.recoverable());
                    job.report["next"] = json!(if job.recoverable() {
                        "factory.resume"
                    } else {
                        "factory.cancel"
                    });
                    job.save()?;
                }
            }
        }
        if job.report["status"] == "interrupted" && !job.recoverable() && job.candidate.is_some() {
            // Stop retaining source once the deadline or recovery budget is spent.
            if let Some(_lock) = lease(&path.with_extension("lease"))? {
                job = Self::read(path)?;
                if job.report["status"] == "interrupted" && !job.recoverable() {
                    job.candidate = None;
                    job.report["resumable"] = json!(false);
                    job.report["next"] = json!("factory.cancel");
                    job.save()?;
                }
            }
        }
        if job.report["cleanup"] == "retained" {
            let dir = path
                .parent()
                .and_then(Path::parent)
                .ok_or("missing job directory")?;
            if reserved(&job.sandbox)
                && !dir
                    .join(format!("{}.box", job.sandbox))
                    .try_exists()
                    .map_err(error)?
            {
                job.report["cleanup"] = json!("clear");
                job.report["session"] = Value::Null;
            }
        }
        Ok(job)
    }
    fn recoverable(&self) -> bool {
        self.report["status"] == "interrupted"
            && !self.cancelled()
            && self.report["resume_count"].as_u64().unwrap_or(0) < 2
            && self
                .candidate
                .as_ref()
                .is_some_and(|c| now() < c.expires_ms)
    }
    fn resume(&mut self, home: &Home, bundle: &Bundle, dir: &Path) -> Result<Request, String> {
        if !self.recoverable() {
            return Err("job_not_resumable".into());
        }
        let saved = self.candidate.as_ref().ok_or("job_not_resumable")?;
        self.profile = saved.profile.clone();
        if self.report["policy_sha256"] != bundle.policy_hash {
            return Err("policy_changed".into());
        }
        self.checkpoint(home, bundle)?;
        saved.work.check_recovery(self, home)?;
        let work = saved.work.clone();
        work.bind(self, home)?;
        let req = Request::Workflow(Box::new(work));
        if req.fingerprint()? != self.fingerprint {
            return Err("job_name_conflict".into());
        }
        req.validate(home, bundle)?;
        let _guard = lease(&home.root.join("factory.lock"))?.ok_or("factory_busy")?;
        self.cleanup(home, bundle, dir)?;
        self.sandbox.clear();
        self.report["resumed_ms"] = json!(now());
        self.report["resume_count"] = json!(self.report["resume_count"].as_u64().unwrap_or(0) + 1);
        self.report["resumable"] = json!(false);
        self.report["status"] = json!("queued");
        self.report["stage"] = json!("queue");
        self.report["cleanup"] = json!("not_started");
        self.report["next"] = json!("factory.status");
        self.save()?;
        Ok(req)
    }
    // Keep work type visible even while queued or when provisioning fails.
    fn describe_request(&mut self, req: &Request) {
        match req {
            Request::Python(inline) => self.report["language"] = inline.language(),
            Request::Project(project) if project.test_only => {
                self.report["test_only"] = json!(true)
            }
            Request::Check(_) => self.report["verification"] = json!(true),
            _ => {}
        }
    }
    fn summary(&self, name: &str) -> Value {
        let mut out = json!({"name":name,"cancel_requested":self.active()&&self.cancelled()});
        for key in [
            "tool",
            "backend",
            "isolation",
            "status",
            "stage",
            "submitted_ms",
            "started_ms",
            "stage_started_ms",
            "finished_ms",
            "interrupted_ms",
            "recovered_ms",
            "resumable",
            "resume_count",
            "resumed_ms",
            "agent_calls",
            "estimated_cost_micros",
            "inventory_partial",
            "dependency_count",
            "coverage_percent",
            "quality",
            "build_cache",
            "review_votes",
            "attempt",
            "provision_retries",
            "language",
            "test_only",
            "max_attempts",
            "verification",
            "telemetry",
            "verified",
            "cleanup",
            "next",
        ] {
            out[key] = self.report[key].clone();
        }
        out["resource_samples"] =
            self.report["resource_samples"]
                .as_array()
                .map_or(Value::Null, |samples| {
                    Value::Array(
                        samples
                            .iter()
                            .filter_map(|sample| {
                                let cpu = sample["cpu_usec"].as_u64();
                                let peak = sample["memory_peak_bytes"].as_u64();
                                (cpu.is_some() || peak.is_some())
                                    .then(|| json!({"cpu_usec":cpu,"memory_peak_bytes":peak}))
                            })
                            .collect(),
                    )
                });
        // Keep export delivery separate from the outcome of the work itself.
        let mut attention = vec![];
        if matches!(out["cleanup"].as_str(), Some("pending" | "unknown")) {
            attention.push("check_cleanup");
        }
        if out["resumable"] == true {
            attention.push("review_recovery");
        }
        if matches!(out["status"].as_str(), Some("failed" | "interrupted"))
            || out["verified"] == false
        {
            attention.push("inspect_job");
        }
        match out["telemetry"].as_str() {
            Some("queued") => attention.push("export_queued"),
            Some("failed" | "partial") => attention.push("check_export"),
            _ => {}
        }
        out["attention"] = json!(attention);
        if verification::is_check(&self.report) {
            return verification::public_view(name, &self.report);
        }
        out
    }
    fn reply(&self) -> Value {
        let name = self
            .path
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or("");
        if verification::is_check(&self.report) {
            verification::public_view(name, &self.report)
        } else {
            self.report.clone()
        }
    }
    fn cancel(&mut self, home: &Home, bundle: &Bundle, dir: &Path) -> Result<(), String> {
        if self.active() {
            let marker = self.path.with_extension("cancel");
            paths::open_append(
                marker.parent().ok_or("missing job directory")?,
                Path::new(marker.file_name().ok_or("missing job name")?),
            )?;
        } else if matches!(self.report["cleanup"].as_str(), Some("pending" | "unknown")) {
            let _job = lease(&self.path.with_extension("lease"))?.ok_or("factory_busy")?;
            let _guard = lease(&home.root.join("factory.lock"))?.ok_or("factory_busy")?;
            let mut latest = Self::read(&self.path)?;
            if matches!(
                latest.report["cleanup"].as_str(),
                Some("pending" | "unknown")
            ) {
                if latest.report["status"] == "interrupted" {
                    latest.candidate = None;
                    latest.report["resumable"] = json!(false);
                    latest.save()?;
                }
                latest.cleanup(home, bundle, dir)?;
                latest.report["cleanup"] = json!("clear");
                latest.report["cleanup_error"] = Value::Null;
                latest.report["next"] = Value::Null;
                latest.report["recovered_ms"] = json!(now());
                latest.save()?;
            }
            *self = latest;
        }
        Ok(())
    }
    fn cancelled(&self) -> bool {
        self.path.with_extension("cancel").exists()
    }
    fn checkpoint(&self, home: &Home, bundle: &Bundle) -> Result<(), String> {
        if self.cancelled() {
            return Err("cancelled".into());
        }
        if let Some(id) = caller::current_caller() {
            if !crate::auth::active_enrollment(home, &id) {
                return Err("caller_revoked".into());
            }
        }
        if managed::profile(home)?.1 != self.profile {
            return Err("runtime_changed".into());
        }
        let current = crate::gate::load_vault_bundle(home).map_err(error)?;
        if current.policy_hash != bundle.policy_hash {
            return Err("policy_changed".into());
        }
        if let Some(tool) = self.report["tool"].as_str() {
            crate::capacity::allows(home, tool)?;
        }
        Ok(())
    }
    fn stage(&mut self, home: &Home, bundle: &Bundle, action: &str) -> Result<(), String> {
        self.checkpoint(home, bundle)?;
        crate::capacity::allows(home, action)?;
        self.start_stage(action)
    }
    fn start_stage(&mut self, action: &str) -> Result<(), String> {
        let when = now();
        if self.report["started_ms"].is_null() {
            self.report["started_ms"] = json!(when);
        }
        self.report["stage_started_ms"] = json!(when);
        self.report["status"] = json!("running");
        self.report["stage"] = json!(action);
        self.save()
    }
    fn note(&mut self, action: &str, status: &str) {
        let when = now();
        let attempt = self.report["attempt"].as_u64().unwrap_or(1);
        let start = self.report["stage_started_ms"].as_u64();
        let took = start.map(|s| when.saturating_sub(s));
        if let Some(steps) = self.report["steps"].as_array_mut() {
            steps.push(json!({"action":action,"status":status,"at_ms":when,"duration_ms":took,"attempt":attempt}));
        }
    }

    fn solve(
        &mut self,
        home: &Home,
        bundle: &Bundle,
        dir: &Path,
        goal: &Goal,
    ) -> Result<String, String> {
        let mut retry: Option<(String, &str)> = None;
        for attempt in 1..=2 {
            self.report["attempt"] = json!(attempt);
            self.stage(home, bundle, "factory.solve")?;
            crate::capacity::allows(home, "mind.ask")?;
            let previous = retry
                .as_ref()
                .map(|(code, reason)| (code.as_str(), *reason));
            let wait = crate::gate::ModelWait {
                deadline_ms: self.report["deadline_ms"]
                    .as_u64()
                    .unwrap_or_else(|| now().saturating_add(30_000)),
                pin: bundle.model_hash.clone(),
                budget: std::sync::Arc::new(std::sync::atomic::AtomicU32::new(2)),
                cancelled: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(
                    self.cancelled(),
                )),
                home: home.clone(),
            };
            let worker =
                crate::gate::with_model_wait(wait, || goal.generate(home, bundle, previous))?;
            self.note("factory.solve", "generated");
            let source = worker.python.clone();
            let result = self.perform(
                home,
                bundle,
                dir,
                &Request::Python(managed::Inline::Python(worker)),
            );
            let reason = match &result {
                Ok(output) if matches_output(output, &goal.expect) => {
                    self.report["solution"] = json!(source);
                    return result;
                }
                Ok(_) => "output_mismatch",
                Err(err) if self.report["stage"] == "test" && err.contains("FAILED (") => {
                    "tests_failed"
                }
                Err(err)
                    if self.report["stage"] == "run"
                        && err.contains("Traceback (most recent call last)") =>
                {
                    "execution_failed"
                }
                Err(_) => return result,
            };
            self.report["stage_started_ms"] = json!(now());
            self.note("acceptance", reason);
            if attempt == 2 {
                return result;
            }
            // Never repair in a modified environment. Stop if we could not confirm removal of the first box.
            self.cleanup(home, bundle, dir)?;
            self.sandbox.clear();
            self.report["tests"] = Value::Null;
            retry = Some((source, reason));
        }
        Err("attempt_limit".into())
    }

    // Recovery ends at the point where source can enter the workspace.
    // A worker error or a lost execution reply can never trigger replay.
    fn provision(
        &mut self,
        home: &Home,
        bundle: &Bundle,
        dir: &Path,
        session: Option<&managed::session::Session>,
    ) -> Result<(), String> {
        loop {
            let alias = caller::new_id("uos-job");
            if ["json", "box"]
                .iter()
                .any(|ext| dir.join(format!("{alias}.{ext}")).exists())
            {
                return Err("sandbox_name_conflict".into());
            }
            self.sandbox = alias;
            self.stage(home, bundle, "sandbox.create")?;
            let created = if let Some(session) = session {
                session.open(home, dir, &self.sandbox, &self.profile)
            } else {
                managed::create_for_job(home, dir, &self.sandbox, &self.profile)
            };
            let state = match &created {
                Ok(row) => row["status"]
                    .as_str()
                    .unwrap_or("sandbox_provisioning_failed"),
                Err(reason) => reason.as_str(),
            };
            self.note("sandbox.create", state);
            if state == "created" {
                return Ok(());
            }
            if session.is_some()
                || !self.report["provision_retries"].is_null()
                || !retryable_start(state)
            {
                return Err(state.to_owned());
            }
            self.report["provision_retries"] = json!(1);
            self.save()?;
            self.cleanup(home, bundle, dir)?;
            self.sandbox.clear();
            self.save()?;
            thread::sleep(Duration::from_millis(300));
            self.checkpoint(home, bundle)?;
        }
    }

    fn perform(
        &mut self,
        home: &Home,
        bundle: &Bundle,
        dir: &Path,
        req: &Request,
    ) -> Result<String, String> {
        if let Request::Check(request) = req {
            self.stage(home, bundle, "factory.submit")?;
            return verification::execute_check(home, bundle, dir, request, self);
        }
        if let Some(session @ managed::session::Session::Attach { .. }) = req.session() {
            self.stage(home, bundle, "sandbox.run")?;
            self.sandbox = session.attach(home, dir, &self.profile)?;
            self.note("session.attach", "ready");
        } else {
            self.provision(home, bundle, dir, req.session())?;
        }
        match req {
            Request::Workflow(_) | Request::Solve(_) => Err("generated_worker_required".into()),
            Request::Replay(r) => r.run(self, home, bundle, dir),
            Request::Prepare(req) => {
                self.stage(home, bundle, "factory.prepare")?;
                let mut plan = req.inspect(home, bundle, dir, &self.sandbox)?;
                plan["onboarding"] = controller::intake(home, bundle, &plan, req.isolation)?;
                self.report["source_sha256"] = plan["source_sha256"].clone();
                let ready = plan["ready"] == true;
                self.report["preparation"] = plan;
                self.note("factory.prepare", if ready { "ready" } else { "blocked" });
                if ready {
                    Ok("ready".into())
                } else {
                    Err("preparation_blocked".into())
                }
            }
            Request::Project(p) if p.test_only => {
                self.stage(home, bundle, "factory.build")?;
                let temp = tempfile::tempdir().map_err(error)?;
                let archive = temp.path().join("source.tar.gz");
                self.report["source_sha256"] = json!(p.source.snapshot(home, bundle, &archive)?);
                let workspace =
                    managed::workspace::Workspace::open(home, dir, &self.sandbox, &p.source)?;
                workspace.prepare(&archive, &[], &Default::default(), &[])?;
                self.note("factory.build", "prepared");
                self.stage(home, bundle, "factory.test")?;
                let output = workspace.test_only()?;
                self.report["tests"] = json!(output);
                self.note("factory.test", "passed");
                Ok("passed".into())
            }
            Request::Project(p) => {
                let source = serde_json::to_string(&p.source).map_err(error)?;
                for (action, text, expected) in [
                    ("factory.build", source.as_str(), "built"),
                    ("factory.test", "", "passed"),
                    ("factory.install", source.as_str(), "installed"),
                    ("factory.run", p.task.as_str(), "completed"),
                ] {
                    self.stage(home, bundle, action)?;
                    let raw = step(home, bundle, dir, action, Some(&self.sandbox), text)?;
                    let result: Value = serde_json::from_str(&raw).map_err(error)?;
                    let status = result["status"].as_str().unwrap_or("failed");
                    self.note(action, status);
                    if action == "factory.build" {
                        self.report["source_sha256"] = result["source_sha256"].clone();
                    }
                    if action == "factory.test" {
                        self.report["tests"] =
                            result.get("output").unwrap_or(&result["error"]).clone();
                    }
                    if status != expected {
                        return Err(result["error"].as_str().unwrap_or(status).to_owned());
                    }
                    if action == "factory.run" {
                        return Ok(result["output"].as_str().unwrap_or_default().to_owned());
                    }
                }
                Err("missing_worker_result".into())
            }
            Request::Check(_) => Err("generated_worker_required".into()),
            Request::Python(p) => {
                self.report["source_sha256"] =
                    json!(hex::encode(Sha256::digest(p.source().as_bytes())));
                self.report["language"] = p.language();
                for stage in ["upload", "test", "build", "run"] {
                    if stage == "test" && p.tests().is_none() || stage == "build" && !p.compiled() {
                        continue;
                    }
                    self.stage(home, bundle, "sandbox.run")?;
                    self.report["stage"] = json!(stage);
                    self.save()?;
                    let output = p
                        .execute(home, dir, &self.sandbox, stage)
                        .inspect_err(|_| self.note(stage, "failed"))?;
                    self.note(stage, "passed");
                    if stage == "test" {
                        self.report["tests"] = json!(output);
                    }
                    if stage == "run" {
                        return Ok(output);
                    }
                }
                Err("missing_inline_result".into())
            }
        }
    }

    // Cleanup is allowed even after policy or caller revocation. This code
    // never operates on a user-provided name or an existing installation.
    fn cleanup(&mut self, home: &Home, bundle: &Bundle, dir: &Path) -> Result<(), String> {
        if self.sandbox.is_empty() {
            return Ok(());
        }
        self.report["stage_started_ms"] = json!(now());
        name_of(Some(&self.sandbox))?;
        if !reserved(&self.sandbox) {
            return Err("invalid_job_sandbox".into());
        }
        if dir.join(format!("{}.json", self.sandbox)).exists() {
            step(home, bundle, dir, "factory.remove", Some(&self.sandbox), "")?;
            self.note("factory.remove", "removed");
            self.report["stage_started_ms"] = json!(now());
        }
        if self.report["status"] == "running" && !self.cancelled() {
            if let Some(sample) = managed::resources(dir, &self.sandbox) {
                if self.report["resource_samples"].is_null() {
                    self.report["resource_samples"] = json!([]);
                }
                if let Some(samples) = self.report["resource_samples"].as_array_mut() {
                    samples.push(sample);
                }
            }
        }
        for _ in 0..5 {
            if !dir.join(format!("{}.box", self.sandbox)).exists() {
                return Ok(());
            }
            let result = match managed::execute(
                home,
                bundle,
                dir,
                "sandbox.remove",
                Some(&self.sandbox),
                "",
            ) {
                Ok(value) => value,
                Err(e)
                    if matches!(
                        e.as_str(),
                        "docker_unavailable"
                            | "gateway_unavailable"
                            | "sandbox_lookup_failed"
                            | "sandbox_delete_failed"
                    ) =>
                {
                    thread::sleep(Duration::from_millis(500));
                    continue;
                }
                Err(e) => return Err(e),
            };
            if result["status"] == "removed" {
                self.note("sandbox.remove", "removed");
                return Ok(());
            }
            thread::sleep(Duration::from_millis(500));
        }
        Err("cleanup_pending".into())
    }

    fn finish(&mut self, result: Result<String, String>, expected: Option<&str>) {
        self.candidate = None;
        let status = match result {
            Ok(output) => {
                let verified = expected.map(|s| matches_output(&output, s));
                self.report["verified"] = json!(verified);
                self.report["output"] = json!(output);
                if verified == Some(false) {
                    self.report["error"] = json!("output_mismatch");
                    "failed"
                } else {
                    "completed"
                }
            }
            Err(msg) if msg == "cancelled" && self.cancelled() => "cancelled",
            Err(msg) => {
                self.report["error"] = json!(msg);
                "failed"
            }
        };
        self.report["status"] = json!(status);
        self.report["finished_ms"] = json!(now());
        self.report["next"] = Value::Null;
    }

    fn run(
        &mut self,
        home: &Home,
        bundle: &Bundle,
        dir: &Path,
        req: Request,
    ) -> Result<Value, String> {
        let start = Instant::now();
        let wait = managed::queue_wait(home).unwrap_or(QUEUE_TIMEOUT);
        let _lock = loop {
            let capacity = crate::capacity::current(home);
            let authorized = capacity.parallel_jobs > 0
                && capacity
                    .allows(self.report["tool"].as_str().unwrap_or_default())
                    .is_ok();
            let checkpoint = self.checkpoint(home, bundle);
            if let Some(reason) = queue_decision(
                start.elapsed(),
                wait,
                self.cancelled(),
                authorized && checkpoint.is_ok(),
                checkpoint.as_ref().err().map(String::as_str) != Some("runtime_changed")
                    && managed::backend(home).is_ok(),
                self.report["deadline_ms"]
                    .as_u64()
                    .is_some_and(|deadline| now() > deadline),
            ) {
                let reason = checkpoint.err().unwrap_or_else(|| reason.into());
                self.finish(Err(reason), None);
                self.save()?;
                return Ok(self.reply());
            }
            if let Some(lock) = worker_lane(
                home,
                dir,
                capacity.parallel_jobs,
                matches!(req, Request::Replay(_)),
            )? {
                if let Err(reason) = self.checkpoint(home, bundle) {
                    self.finish(Err(reason), None);
                    self.save()?;
                    return Ok(self.reply());
                }
                if self.report["deadline_ms"]
                    .as_u64()
                    .is_some_and(|deadline| now() > deadline)
                {
                    self.finish(Err("job_deadline".into()), None);
                    self.save()?;
                    return Ok(self.reply());
                }
                break lock;
            }
            thread::sleep(Duration::from_millis(100));
        };
        if !matches!(req, Request::Replay(_)) {
            managed::session::reap(dir)
        }
        let result = req.validate(home, bundle).and_then(|_| {
            if self.report["backend"] != json!(managed::backend(home)?) {
                return Err("backend_mismatch".into());
            }
            match &req {
                Request::Workflow(work) => work.run(self, home, bundle, dir),
                Request::Solve(goal) => self.solve(home, bundle, dir, goal),
                _ => self.perform(home, bundle, dir, &req),
            }
        });
        if result.is_err() && self.report["status"] == "running" {
            let stage = self.report["stage"].as_str().unwrap_or("queue").to_owned();
            if self.report["steps"]
                .as_array()
                .and_then(|s| s.last())
                .is_none_or(|step| step["action"] != stage && step["action"] != "acceptance")
            {
                self.note(&stage, "failed");
            }
        }
        let last_stage = self.report["stage"].take();
        let stage_start = self.report["stage_started_ms"].take();
        self.report["stage"] = json!("cleanup");
        self.report["stage_started_ms"] = json!(now());
        self.report["cleanup"] = json!("in_progress");
        // A failed progress write must never suppress cleanup.
        let _ = self.save();
        let keep = req.session().is_some()
            && result.as_ref().is_ok_and(|out| {
                req.expected()
                    .is_none_or(|expected| matches_output(out, expected))
            })
            && self.checkpoint(home, bundle).is_ok();
        let retained = if keep {
            managed::session::retain(home, dir, &self.sandbox)
                .ok()
                .flatten()
        } else {
            None
        };
        if let Some(session) = retained {
            self.report["session"] = session;
            self.report["cleanup"] = json!("retained");
        } else {
            match self.cleanup(home, bundle, dir) {
                Ok(()) => self.report["cleanup"] = json!("clear"),
                Err(err) => {
                    self.report["cleanup"] = json!("pending");
                    self.report["cleanup_error"] = json!(err);
                }
            }
        }
        self.report["stage"] = last_stage;
        self.report["stage_started_ms"] = stage_start;
        if matches!(req, Request::Check(_)) {
            verification::finish_check(self, home, result);
        } else {
            self.finish(result, req.expected());
        }
        if self.report["cleanup"] == "pending" {
            self.report["next"] = json!("factory.cancel");
        }
        self.save()?;
        if verification::is_check(&self.report) {
            return Ok(self.reply());
        }
        if let Some(state) = telemetry::submit(home, bundle, self) {
            self.report["telemetry"] = json!(state);
            self.save()?;
        }
        Ok(self.report.clone())
    }
}

fn list(root: &Path) -> Result<Value, String> {
    let mut candidates = Vec::new();
    if root.exists() {
        for entry in fs::read_dir(root).map_err(error)? {
            let path = entry.map_err(error)?.path();
            if path.extension().is_some_and(|s| s == "json") {
                let name = name_of(path.file_stem().and_then(|s| s.to_str()))?;
                let safe = paths::confined_join(root, Path::new(&format!("{name}.json")))?;
                candidates.push((
                    fs::metadata(&safe)
                        .and_then(|m| m.modified())
                        .map_err(error)?,
                    name.to_owned(),
                    safe,
                ));
            }
        }
    }
    // Avoid deserializing each historic worker result on a small device.
    candidates.sort_unstable_by(|a, b| b.cmp(a));
    let mut entries = Vec::new();
    for (_, name, path) in candidates.into_iter().take(32) {
        let job = Job::inspect(&path)?;
        if verification::owned_by_caller(&job).is_err() {
            continue;
        }
        entries.push(job.summary(&name));
    }
    let mut response = json!({});
    if !entries.is_empty() {
        response["analytics"] = analytics::summarize(&entries);
    }
    response["jobs"] = Value::Array(entries);
    Ok(response)
}

pub(super) fn execute(
    home: &Home,
    bundle: &Bundle,
    dir: &Path,
    action: &str,
    target: Option<&str>,
    text: &str,
) -> Result<Value, String> {
    let root = paths::confined_join(dir, Path::new("jobs"))?;
    if native::handles(action, target, text) {
        return native::execute(home, bundle, dir, action, target, text);
    }
    if controller::ACTIONS.contains(&action) {
        return controller::execute(home, bundle, dir, action, target, text);
    }
    if action == "factory.onboard" {
        return onboard::inspect(home, bundle, dir, target, text);
    }
    if action == "factory.discover" {
        return workflow::discover(home, bundle);
    }
    if action == "factory.metrics" {
        if target.is_some() {
            return Err("metrics_takes_no_target".into());
        }
        if !text.is_empty() {
            return targets::sample(dir, Some(text));
        }
        return metrics::extract(&root, dir);
    }
    if action == "factory.jobs" {
        return list(&root);
    }
    let name = name_of(target)?;
    let path = paths::confined_join(&root, Path::new(&format!("{name}.json")))?;
    if matches!(action, "factory.artifacts" | "factory.publish") {
        let job = Job::inspect(&path)?;
        let artifact = evidence::verified(home, &job)?;
        if action == "factory.publish" {
            let requirement: crate::factory::Isolation = job
                .report
                .get("isolation")
                .map(|v| serde_json::from_value(v.clone()).map_err(error))
                .transpose()?
                .unwrap_or_default();
            return delivery::publish(&requirement.scope(home), bundle, &job, &artifact, text);
        }
        return artifact.read(text);
    }
    if action == "factory.status" {
        let mut job = Job::inspect(&path)?;
        // After an uncertain send, verify the entire original typed request
        // before adopting a job whose name may already have been taken.
        if text == "diagnostic" {
            return verification::read_diagnostic(home, name);
        }
        if text == "review" {
            return verification::read_review(home, name);
        }
        if verification::is_readback(text) {
            return verification::readback(home, name, &job, text);
        }
        if text == "feedback" {
            return verification::read_feedback(home, &job);
        }
        if !text.is_empty() {
            let tool = job.report["tool"].as_str().ok_or("unknown_job_action")?;
            if Request::parse(tool, text)?.fingerprint()? != job.fingerprint {
                return Err("job_name_conflict".into());
            }
            job.report["request_matches"] = json!(true);
        }
        verification::owned_by_caller(&job)?;
        if verification::is_check(&job.report) {
            let mut view = verification::public_view(name, &job.report);
            if !text.is_empty() && view["verification"] == true {
                view["request_matches"] = json!(true);
            }
            return Ok(view);
        }
        return Ok(job.report);
    }
    if action == "factory.cancel" {
        if text == "session" {
            let _guard = lease(&home.root.join("factory.lock"))?.ok_or("factory_busy")?;
            let mut job = Job::read(&path)?;
            if job.report["cleanup"] != "retained" || job.report["session"]["id"] != job.sandbox {
                return Err("session_missing".into());
            }
            job.cleanup(home, bundle, dir)?;
            job.report["cleanup"] = json!("clear");
            job.report["session"] = Value::Null;
            job.save()?;
            return Ok(job.report);
        }
        if text == "objective" {
            return controller::cancel(home, bundle, dir, name);
        }
        if !text.is_empty() {
            return Err("invalid_cancel_scope".into());
        }
        let mut job = Job::inspect(&path)?;
        verification::owned_by_caller(&job)?;
        job.cancel(home, bundle, dir)?;
        if job.active() {
            return Ok(
                json!({"status":"cancellation_requested","name":name,"next":"factory.status"}),
            );
        }
        if verification::is_check(&job.report) {
            return Ok(verification::public_view(name, &job.report));
        }
        return Ok(job.report);
    }
    let recover = action == "factory.resume";
    if recover && (!text.is_empty() || !Job::inspect(&path)?.recoverable()) {
        return Err("job_not_resumable".into());
    }
    let initial = if recover {
        None
    } else {
        let request = Request::parse(action, text)?;
        let fingerprint = request.fingerprint()?;
        if path.exists() {
            let old = Job::inspect(&path)?;
            if old.fingerprint != fingerprint {
                return Err("job_name_conflict".into());
            }
            if let Request::Check(request) = &request {
                verification::recheck_existing(home, request, &old)?;
                return Ok(verification::public_view(name, &old.report));
            }
            return Ok(old.report);
        }
        Some((request, fingerprint))
    };
    let isolation = match &initial {
        Some((request, _)) => request.isolation(),
        None => {
            Job::inspect(&path)?
                .candidate
                .ok_or("job_not_resumable")?
                .work
                .isolation
        }
    };
    let scoped = isolation.scope(home);
    let home = &scoped;
    if let Some((request, _)) = &initial {
        request.validate(home, bundle)?;
    }
    fs::create_dir_all(&root).map_err(error)?;
    let mut ticket = None;
    for slot in 0..crate::capacity::current(home).queue_capacity {
        ticket = lease(&home.root.join(format!("factory-slot-{slot}.lock")))?;
        if ticket.is_some() {
            break;
        }
    }
    let ticket = ticket.ok_or("factory_queue_full")?;
    let active = lease(&path.with_extension("lease"))?.ok_or("job_being_submitted")?;
    let (mut job, request) = if let Some((request, fingerprint)) = initial {
        if path.exists() {
            return Err("job_name_conflict".into());
        }
        let (backend, profile) = managed::profile(home)?;
        let mut job = Job {
            path,
            profile,
            fingerprint,
            candidate: None,
            sandbox: String::new(),
            report: json!({
                "name":name,"policy_sha256":bundle.policy_hash,"status":"queued","stage":"queue","tool":action,"backend":backend,"isolation":isolation,"submitted_ms":now(),
                "steps":[],"verified":null,"cleanup":"not_started","next":"factory.status"
            }),
        };
        job.describe_request(&request);
        if let Request::Workflow(work) = &request {
            work.bind(&mut job, home)?;
        }
        if let Request::Check(check) = &request {
            verification::bind_check(home, check, &mut job)?;
        }
        job.save()?;
        (job, request)
    } else {
        let mut job = Job::read(&path)?;
        let request = job.resume(home, bundle, dir)?;
        (job, request)
    };
    let accepted = job.report.clone();
    let home = home.clone();
    let bundle = bundle.clone();
    let dir = dir.to_owned();
    let id = caller::current_caller();
    let pinned = matches!(request, Request::Solve(_) | Request::Workflow(_))
        .then(|| crate::provider::snapshot(&home));
    let run = move || {
        let _pin = pinned.map(|config| crate::provider::pin_snapshot(&home, config));
        let _leases = (active, ticket);
        caller::with_caller(id, || job.run(&home, &bundle, &dir, request))
    };
    if matches!(caller::current_origin(), None | Some(Origin::Direct)) {
        run()
    } else {
        thread::Builder::new()
            .name("factory-job".into())
            .spawn(run)
            .map_err(error)?;
        if verification::is_check(&accepted) {
            Ok(verification::public_view(name, &accepted))
        } else {
            Ok(accepted)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn record(path: PathBuf) -> Job {
        Job {
            path,
            sandbox: String::new(),
            candidate: None,
            fingerprint: "example".into(),
            profile: String::new(),
            report: json!({"status":"queued","stage":"queue","cleanup":"not_started","verified":null,"steps":[]}),
        }
    }

    #[test]
    fn summaries_describe_queued_work_and_exclude_private_session_data() {
        let mut job = record(PathBuf::new());
        job.describe_request(
            &Request::parse("sandbox.run", r#"{"language":"node","code":"private"}"#).unwrap(),
        );
        assert_eq!(job.summary("check")["language"], "node");
        job.report["session"] = json!({"id":"private"});
        job.report["cleanup"] = json!("retained");
        job.report["status"] = json!("completed");
        job.report["verified"] = json!(true);
        let summary = job.summary("check");
        assert_eq!(summary["attention"], json!([]));
        assert!(!summary.to_string().contains("private"));

        let mut job = record(PathBuf::new());
        job.describe_request(&Request::parse("factory.submit", r#"{"source":{"repo":"local:logs","revision":"rev","backend":"docker","build":"python"},"test_only":true}"#).unwrap());
        job.report["resource_samples"] =
            json!([{"cpu_usec":0,"memory_peak_bytes":42,"id":"private"},{"error":"private"}]);
        let summary = job.summary("test");
        assert_eq!(summary["test_only"], true);
        assert_eq!(
            summary["resource_samples"],
            json!([{"cpu_usec":0,"memory_peak_bytes":42}])
        );
    }
    #[test]
    fn uos_h07_queue_wait_expires_default_and_honors_approved_limit() {
        assert_eq!(QUEUE_TIMEOUT, Duration::from_secs(600));
        assert_eq!(
            queue_decision(
                Duration::from_secs(601),
                QUEUE_TIMEOUT,
                false,
                true,
                true,
                false
            ),
            Some("queue_timeout")
        );
        assert_eq!(
            queue_decision(
                Duration::from_secs(601),
                Duration::from_secs(900),
                false,
                true,
                true,
                false
            ),
            None
        );
        assert_eq!(
            queue_decision(
                Duration::from_secs(600),
                QUEUE_TIMEOUT,
                false,
                true,
                true,
                false
            ),
            None
        );
        assert_eq!(
            queue_decision(
                Duration::from_secs(10),
                QUEUE_TIMEOUT,
                true,
                true,
                true,
                false
            ),
            Some("cancelled")
        );
        assert_eq!(
            queue_decision(
                Duration::from_secs(10),
                QUEUE_TIMEOUT,
                false,
                false,
                true,
                false
            ),
            Some("feature_disabled")
        );
        assert_eq!(
            queue_decision(
                Duration::from_secs(10),
                QUEUE_TIMEOUT,
                false,
                true,
                false,
                false
            ),
            Some("runtime_changed")
        );
        assert_eq!(
            queue_decision(
                Duration::from_secs(10),
                QUEUE_TIMEOUT,
                false,
                true,
                true,
                true
            ),
            Some("job_deadline")
        );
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

    fn queue_fixture() -> (tempfile::TempDir, Home, Bundle, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let home = Home::new(root.path());
        home.ensure_layout().unwrap();
        copy_tree(
            &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("trusted"),
            &home.vault_dir(),
        );
        fs::create_dir_all(root.path().join("factory")).unwrap();
        fs::write(
            root.path().join("factory/runtime.json"),
            r#"{"backend":"docker","image":"builder","inline_python":true}"#,
        )
        .unwrap();
        let bundle = crate::bundle::load_unsigned(&home.vault_dir()).unwrap();
        let dir = root.path().join("factory");
        (root, home, bundle, dir)
    }

    #[test]
    fn uos_h07_job_path_honors_deadline_and_runtime_before_allocation() {
        let (_root, home, bundle, dir) = queue_fixture();
        // A concurrent fork can briefly inherit a released lease.
        let lease_worker = || {
            (0..200).find_map(|_| {
                let lease = worker(&home, &dir, 1).unwrap();
                if lease.is_none() {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                lease
            })
        };
        let held = lease_worker().unwrap();
        let (_backend, profile) = managed::profile(&home).unwrap();
        let mut job = record(dir.join("jobs/deadline.json"));
        fs::create_dir_all(dir.join("jobs")).unwrap();
        job.profile = profile.clone();
        job.report["tool"] = json!("sandbox.run");
        job.report["policy_sha256"] = json!(bundle.policy_hash);
        job.report["deadline_ms"] = json!(1);
        job.report["backend"] = json!("docker");
        let req = Request::parse("sandbox.run", r#"{"python":"print(1)"}"#).unwrap();
        let report = job.run(&home, &bundle, &dir, req).unwrap();
        assert_eq!(report["error"], "job_deadline");
        assert!(job.sandbox.is_empty());
        drop(held);
        assert!(lease_worker().is_some());

        let held = lease_worker().unwrap();
        let mut job = record(dir.join("jobs/wait-deadline.json"));
        job.profile = managed::profile(&home).unwrap().1;
        job.report["tool"] = json!("sandbox.run");
        job.report["policy_sha256"] = json!(bundle.policy_hash);
        job.report["deadline_ms"] = json!(now() + 250);
        job.report["backend"] = json!("docker");
        let req = Request::parse("sandbox.run", r#"{"python":"print(1)"}"#).unwrap();
        let report = job.run(&home, &bundle, &dir, req).unwrap();
        assert_eq!(report["error"], "job_deadline");
        assert!(job.sandbox.is_empty());
        drop(held);
        assert!(lease_worker().is_some());

        let held = lease_worker().unwrap();
        let mut job = record(dir.join("jobs/runtime.json"));
        job.profile = profile;
        job.report["tool"] = json!("sandbox.run");
        job.report["policy_sha256"] = json!(bundle.policy_hash);
        job.report["deadline_ms"] = json!(now() + 60_000);
        job.report["backend"] = json!("docker");
        fs::write(
            home.root.join("factory/runtime.json"),
            r#"{"backend":"docker","image":"other","inline_python":true}"#,
        )
        .unwrap();
        let req = Request::parse("sandbox.run", r#"{"python":"print(1)"}"#).unwrap();
        let report = job.run(&home, &bundle, &dir, req).unwrap();
        assert_eq!(report["error"], "runtime_changed");
        assert!(job.sandbox.is_empty());
        drop(held);
        assert!(lease_worker().is_some());
    }

    #[test]
    fn export_attention_never_changes_the_job_result() {
        let mut job = record(PathBuf::new());
        job.report =
            json!({"status":"completed","verified":true,"cleanup":"clear","telemetry":"queued"});
        assert_eq!(job.summary("ok")["attention"], json!(["export_queued"]));
        for state in ["failed", "partial"] {
            job.report["telemetry"] = json!(state);
            let summary = job.summary("ok");
            assert_eq!(summary["attention"], json!(["check_export"]));
            assert_eq!(summary["status"], "completed");
            assert_eq!(summary["verified"], true);
        }
        job.report["telemetry"] = json!("exported");
        assert_eq!(job.summary("ok")["attention"], json!([]));
        job.report = json!({"status":"interrupted","resumable":true,"cleanup":"unknown"});
        assert_eq!(
            job.summary("lost")["attention"],
            json!(["check_cleanup", "review_recovery", "inspect_job"])
        );
    }

    // Another test's child process can hold a copy of a dropped lock until exec.
    fn released<T>(mut take: impl FnMut() -> Result<Option<T>, String>) -> T {
        for _ in 0..200 {
            if let Some(lock) = take().unwrap() {
                return lock;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the released lock stayed busy");
    }

    #[test]
    fn replay_can_serve_during_build_without_bypassing_device_limits() {
        let temp = tempfile::tempdir().unwrap();
        let home = Home::new(temp.path());
        let [a, b, c] = ["first", "second", "third"].map(|s| temp.path().join(s));
        for path in [&a, &b, &c] {
            fs::create_dir(path).unwrap();
        }
        let one = worker(&home, &a, 2).unwrap().unwrap();
        assert!(worker(&home, &a, 2).unwrap().is_none());
        assert!(worker_lane(&home, &a, 1, true).unwrap().is_none());
        let serving = released(|| worker_lane(&home, &a, 2, true));
        assert!(worker(&home, &b, 2).unwrap().is_none());
        drop(serving);
        let two = released(|| worker(&home, &b, 2));
        assert!(worker(&home, &c, 2).unwrap().is_none());
        assert!(lease(&home.root.join("factory.lock")).unwrap().is_none());
        drop(one);
        assert!(worker(&home, &c, 1).unwrap().is_none());
        drop(two);
        drop(released(|| worker(&home, &c, 1)));
        let _manual = released(|| lease(&home.root.join("factory.lock")));
        assert!(worker(&home, &b, 4).unwrap().is_none());
    }

    #[test]
    fn isolation_is_part_of_the_request_and_cannot_be_native() {
        let a = Request::parse("sandbox.run", r#"{"python":"pass"}"#).unwrap();
        let b =
            Request::parse("sandbox.run", r#"{"python":"pass","isolation":"managed"}"#).unwrap();
        let c =
            Request::parse("sandbox.run", r#"{"python":"pass","isolation":"microvm"}"#).unwrap();
        assert_eq!(a.fingerprint().unwrap(), b.fingerprint().unwrap());
        assert_ne!(a.fingerprint().unwrap(), c.fingerprint().unwrap());
        assert!(
            Request::parse("sandbox.run", r#"{"python":"pass","isolation":"native"}"#).is_err()
        );
        assert!(Request::parse(
            "factory.execute",
            r#"{"pipeline":"sales","goal":"test","isolation":"host"}"#
        )
        .is_err());
    }

    #[test]
    fn inline_contracts_are_closed_and_fingerprinted() {
        for lang in ["node", "rust", "go"] {
            let body = json!({"language":lang,"code":"example","tests":"suite","expect":"42"});
            let first = Request::parse("sandbox.run", &body.to_string()).unwrap();
            assert_eq!(first.expected(), Some("42"));
            let mut changed = body.clone();
            changed["tests"] = json!("other");
            assert_ne!(
                first.fingerprint().unwrap(),
                Request::parse("sandbox.run", &changed.to_string())
                    .unwrap()
                    .fingerprint()
                    .unwrap()
            );
        }
        for request in [
            json!({"language":"bash","code":"example"}),
            json!({"language":"rust","python":"example"}),
            json!({"language":"go","code":"example","command":"worker"}),
            json!({"language":"node","code":"example","python":"example"}),
            json!({"python":"pass","session":{"id":"foo","max_runs":3,"ttl_seconds":55}}),
            json!({"code":"example","language":"node","tests":" "}),
        ] {
            assert!(Request::parse("sandbox.run", &request.to_string()).is_err());
        }
    }
    #[test]
    fn test_only_excludes_worker_execution() {
        let mut body = json!({"source":{"repo":"local:logs","revision":"rev","backend":"docker","build":"python"},"test_only":true});
        assert_eq!(
            Request::parse("factory.submit", &body.to_string())
                .unwrap()
                .expected(),
            Some("passed")
        );
        body["task"] = json!("should not run");
        assert!(Request::parse("factory.submit", &body.to_string()).is_err());
        for reason in [
            "output_mismatch",
            "isolation_unavailable",
            "sandbox_identity_changed",
            "sandbox_policy_changed",
            "execution_failed",
            "policy_denied",
            "source_upload_failed",
        ] {
            assert!(!retryable_start(reason));
        }
        assert!(retryable_start("docker_unavailable"));
    }
    #[test]
    fn request_shape_limits_execution_and_makes_retries_stable() {
        for text in [
            r#"{"python":" "}"#,
            r#"{"python":"pass","tests":" "}"#,
            r#"{"python":"pass","image":"caller"}"#,
            r#"{"python":"pass","backend":"native"}"#,
            r#"{"python":"pass","command":"custom"}"#,
        ] {
            assert!(Request::parse("sandbox.run", text).is_err());
        }
        assert!(Request::parse("factory.submit",r#"{"source":{"repo":"local:logs","revision":"rev","backend":"native","build":"python"},"task":"test"}"#).is_err());
        let fingerprint = |text| {
            Request::parse("sandbox.run", text)
                .unwrap()
                .fingerprint()
                .unwrap()
        };
        let original = fingerprint(r#"{"python":"print(42)","expect":"42"}"#);
        assert_eq!(
            original,
            fingerprint(r#"{"expect":"42","input":"","python":"print(42)"}"#)
        );
        assert_ne!(
            original,
            fingerprint(r#"{"python":"print(42)","expect":"41"}"#)
        );
        assert!(reserved("uos-job-0abcdef012345678"));
        assert!(!reserved("reviewer"));
    }

    #[test]
    fn interrupted_job_cannot_be_silently_replayed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("work.json");
        let lock = lease(&path.with_extension("lease")).unwrap().unwrap();
        record(path.clone()).save().unwrap();
        assert_eq!(Job::inspect(&path).unwrap().report["status"], "queued");
        drop(lock);
        let report = released(|| {
            let report = Job::inspect(&path).unwrap().report;
            Ok((report["status"] != "queued").then_some(report))
        });
        assert_eq!(report["status"], "interrupted");
        assert_eq!(report["cleanup"], "unknown");
        assert_eq!(report["next"], "factory.cancel");
        assert_eq!(Job::read(&path).unwrap().report, report);
    }

    #[test]
    fn successful_exit_and_acceptance_are_distinct() {
        for (expected, status, verified) in [
            (Some("42"), "completed", json!(true)),
            (Some(" 42"), "failed", json!(false)),
            (None, "completed", Value::Null),
        ] {
            let mut job = record(PathBuf::new());
            job.finish(Ok("42\r\n".into()), expected);
            assert_eq!(job.report["status"], status);
            assert_eq!(job.report["verified"], verified);
            assert_eq!(job.report["output"], "42\r\n");
        }
    }

    #[test]
    fn history_lists_only_the_latest_summaries() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..34 {
            let mut job = record(dir.path().join(format!("job-{i}.json")));
            job.finish(Ok("private".into()), None);
            job.save().unwrap();
        }
        let summary = list(dir.path()).unwrap();
        assert_eq!(summary["jobs"].as_array().unwrap().len(), 32);
        assert!(!summary.to_string().contains("private"));
    }

    fn model_home() -> (tempfile::TempDir, Home) {
        let dir = tempfile::tempdir().unwrap();
        let home = Home::new(dir.path());
        home.ensure_layout().unwrap();
        fs::write(
            home.llm_state_path(),
            r#"{"driver":"stub","model":"useless-stub","model_hash":"pin-a","manifest_hash":"m"}"#,
        )
        .unwrap();
        (dir, home)
    }

    fn wait(home: &Home, deadline_ms: u64, budget: u32, cancelled: bool) -> crate::gate::ModelWait {
        crate::gate::ModelWait {
            deadline_ms,
            pin: "pin-a".into(),
            budget: std::sync::Arc::new(std::sync::atomic::AtomicU32::new(budget)),
            cancelled: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(cancelled)),
            home: home.clone(),
        }
    }

    #[test]
    fn uos_a04_wait_past_ten_seconds_succeeds_inside_the_deadline() {
        let (_dir, home) = model_home();
        crate::gate::set_test_clock(Some(1_000));
        let held = crate::gate::hold_model(&home).unwrap();
        let home2 = home.clone();
        let waiter = std::thread::spawn(move || {
            crate::gate::set_test_clock(Some(12_000));
            crate::gate::with_model_wait(wait(&home2, 20_000, 1, false), || {
                crate::gate::hold_model(&home2)
            })
        });
        std::thread::sleep(std::time::Duration::from_millis(80));
        crate::gate::set_test_clock(Some(12_000));
        drop(held);
        let acquired = waiter.join().unwrap();
        assert!(acquired.is_ok());
        crate::gate::set_test_clock(None);
    }

    #[test]
    fn uos_a04_cancel_expiry_pin_and_failed_release_stop_or_free_the_call() {
        let (_dir, home) = model_home();
        crate::gate::set_test_clock(Some(1_000));
        let held = crate::gate::hold_model(&home).unwrap();
        let cancelled = crate::gate::with_model_wait(wait(&home, 20_000, 1, true), || {
            crate::gate::hold_model(&home)
        });
        assert!(cancelled.is_err());
        let expired = crate::gate::with_model_wait(wait(&home, 500, 1, false), || {
            crate::gate::hold_model(&home)
        });
        assert!(expired.unwrap_err().to_string().contains("expired"));
        fs::write(
            home.llm_state_path(),
            r#"{"driver":"stub","model":"other","model_hash":"pin-b","manifest_hash":"m"}"#,
        )
        .unwrap();
        let changed = crate::gate::with_model_wait(wait(&home, 20_000, 1, false), || {
            crate::gate::hold_model(&home)
        });
        assert!(changed.unwrap_err().to_string().contains("pin"));
        drop(held);
        let budget = wait(&home, 20_000, 1, false);
        let counter = budget.budget.clone();
        fs::write(
            home.llm_state_path(),
            r#"{"driver":"stub","model":"useless-stub","model_hash":"pin-a","manifest_hash":"m"}"#,
        )
        .unwrap();
        let first = crate::gate::with_model_wait(budget.clone(), || crate::gate::hold_model(&home));
        assert!(first.is_ok());
        drop(first);
        assert_eq!(counter.load(std::sync::atomic::Ordering::SeqCst), 0);
        let second = crate::gate::with_model_wait(budget, || crate::gate::hold_model(&home));
        assert!(second.unwrap_err().to_string().contains("budget"));
        let released = crate::gate::hold_model(&home);
        assert!(released.is_ok());
        crate::gate::set_test_clock(None);
    }
}
