//! Typed agent workflows over operator-approved records. Callers name an opaque
//! reference and never a host path, credential or command.
use super::{evidence, name_of, now, verification};
use crate::{
    bundle::Bundle,
    caller,
    context::Origin,
    paths,
    state::{write_private, Home},
};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Seek, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

const UNAVAILABLE: &str = "workflow_unavailable";
const INVALID: &str = "invalid_workflow_request";
const MAX_RECORD: u64 = 512 * 1024;
const MAX_STATE: u64 = 1024 * 1024;

struct Workflow {
    name: &'static str,
    reads: &'static [&'static str],
    writes: &'static [&'static str],
    handler: &'static str,
}

macro_rules! workflow {
    ($name:literal, $file:literal, [$($r:literal),*], [$($w:literal),*]) => {
        Workflow {
            name: $name,
            reads: &[$($r),*],
            writes: &[$($w),*],
            handler: include_str!(concat!("native/", $file, ".py")),
        }
    };
}

macro_rules! libraries {
    ($($path:literal),* $(,)?) => {
        &[$(($path, include_str!(concat!("../../../", $path)))),*]
    };
}

const WORKFLOWS: &[Workflow] = &[
    workflow!(
        "check-draft",
        "check_draft",
        ["status"],
        ["propose", "request-review", "decide", "withdraw"]
    ),
    workflow!(
        "pr-check",
        "pr_check",
        ["plan", "status"],
        ["check", "report"]
    ),
    workflow!("issue-proposal", "issue_proposal", ["status"], ["propose"]),
    workflow!(
        "dependency-proposal",
        "dependency_proposal",
        ["status"],
        ["propose", "recheck"]
    ),
    workflow!("review-eligibility", "review_eligibility", ["status"], []),
    workflow!(
        "study",
        "study",
        ["status", "replay-status"],
        ["blind", "freeze", "replay", "score"]
    ),
    workflow!(
        "comparison",
        "comparison",
        ["reviewer", "agents", "pilot"],
        []
    ),
    workflow!("host-evidence", "host_evidence", ["status"], []),
    workflow!(
        "rollout-rehearsal",
        "rollout_rehearsal",
        ["status"],
        ["rehearse", "observe"]
    ),
    workflow!(
        "recovery-rehearsal",
        "recovery_rehearsal",
        ["status"],
        ["run"]
    ),
    workflow!(
        "restore-rehearsal",
        "restore_rehearsal",
        ["status"],
        ["run"]
    ),
    workflow!(
        "device-continuity",
        "device_continuity",
        ["capacity", "edge"],
        []
    ),
    workflow!("infra-review", "infra_review", ["review"], []),
];

const LIBRARIES: &[(&str, &str)] = libraries![
    "examples/factory/acceptance.py",
    "examples/factory/application.py",
    "examples/factory/events.py",
    "examples/factory/health.py",
    "examples/factory/infra_review.py",
    "examples/factory/isolation.py",
    "examples/factory/issue.py",
    "examples/factory/maintenance.py",
    "examples/factory/metrics.py",
    "examples/factory/native.py",
    "examples/factory/onboard.py",
    "examples/factory/pool.py",
    "examples/factory/pr_check.py",
    "examples/factory/program.py",
    "examples/factory/project.py",
    "examples/factory/provision.py",
    "examples/factory/regression.py",
    "examples/factory/release.py",
    "examples/factory/role.py",
    "examples/factory/scaffold.py",
    "examples/factory/submit.py",
    "scripts/agent_docker.py",
    "scripts/agent_setup.py",
    "scripts/pr_trial.py",
    "scripts/trial_replay.py",
    "scripts/agent_comparison.py",
    "scripts/pilot_summary.py",
    "scripts/check_verification_run.py",
    "scripts/check_verifier_image.py",
    "image/Dockerfile.verifier",
    "scripts/controller_smoke.py",
    "scripts/language_smoke.py",
    "src/factory/tasks.json",
    "scripts/verification_smoke.py",
    "scripts/runtime_conformance.py",
];

const DRIVER: &str = include_str!("native/driver.py");

#[path = "native/effects.rs"]
mod effects;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    workflow: String,
    #[serde(rename = "ref")]
    reference: String,
    op: String,
    #[serde(default)]
    input: Map<String, Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Readiness {
    #[serde(rename = "ref")]
    reference: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    roles: BTreeMap<String, Vec<String>>,
    data: Value,
}

fn find(name: &str) -> Option<&'static Workflow> {
    WORKFLOWS.iter().find(|w| w.name == name)
}

pub(super) fn handles(action: &str, target: Option<&str>, text: &str) -> bool {
    match action {
        "factory.onboard" => target.and_then(find).is_some(),
        "factory.objective" | "factory.progress" => {
            text.starts_with('{')
                && serde_json::from_str::<Value>(text).is_ok_and(|v| v.get("workflow").is_some())
        }
        _ => false,
    }
}

fn actor(home: &Home) -> Result<String, String> {
    if home.guest.is_some() {
        return Err(UNAVAILABLE.into());
    }
    match caller::current_caller() {
        Some(id) if crate::auth::active_enrollment(home, &id) => Ok(id),
        Some(_) => Err(UNAVAILABLE.into()),
        None if matches!(
            caller::current_origin(),
            None | Some(Origin::Direct) | Some(Origin::OwnerChat)
        ) =>
        {
            Ok("operator".into())
        }
        None => Err(UNAVAILABLE.into()),
    }
}

fn private_read(root: &Path, relative: &str, max: u64) -> Result<Option<Vec<u8>>, String> {
    let path = paths::confined_join(root, Path::new(relative)).map_err(|_| UNAVAILABLE)?;
    let meta = match fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(UNAVAILABLE.into()),
    };
    if !meta.file_type().is_file() || meta.len() > max {
        return Err(UNAVAILABLE.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o077 != 0 {
            return Err(UNAVAILABLE.into());
        }
    }
    let mut raw = Vec::new();
    paths::open_read(root, Path::new(relative))
        .map_err(|_| UNAVAILABLE)?
        .take(max + 1)
        .read_to_end(&mut raw)
        .map_err(|_| UNAVAILABLE)?;
    if raw.len() as u64 > max {
        return Err(UNAVAILABLE.into());
    }
    Ok(Some(raw))
}

fn read_json(root: &Path, relative: &str) -> Result<Value, String> {
    match private_read(root, relative, MAX_STATE)? {
        Some(raw) => serde_json::from_slice(&raw).map_err(|_| UNAVAILABLE.into()),
        None => Ok(Value::Null),
    }
}

fn bounded_json(value: &Value) -> Result<String, String> {
    let text = value.to_string();
    if text.len() as u64 > MAX_STATE {
        return Err(UNAVAILABLE.into());
    }
    Ok(text)
}

fn save(path: &Path, value: &Value) -> Result<(), String> {
    write_private(path, &bounded_json(value)?).map_err(|_| UNAVAILABLE.into())
}

struct Scope<'a> {
    home: &'a Home,
    bundle: &'a Bundle,
    dir: &'a Path,
    workflow: &'static Workflow,
    reference: String,
    caller: String,
    roles: Vec<String>,
    record: Record,
    digest: String,
}

impl<'a> Scope<'a> {
    fn open(
        home: &'a Home,
        bundle: &'a Bundle,
        dir: &'a Path,
        workflow: &'static Workflow,
        reference: &str,
    ) -> Result<Self, String> {
        let caller = actor(home)?;
        let relative = format!("factory/native/{}/{reference}.json", workflow.name);
        let raw = private_read(&home.root, &relative, MAX_RECORD)?.ok_or(UNAVAILABLE)?;
        let record: Record = serde_json::from_slice(&raw).map_err(|_| UNAVAILABLE)?;
        let roles: Vec<String> = record
            .roles
            .iter()
            .filter(|(_, members)| members.contains(&caller))
            .map(|(role, _)| role.clone())
            .collect();
        if roles.is_empty() {
            return Err(UNAVAILABLE.into());
        }
        Ok(Self {
            home,
            bundle,
            dir,
            workflow,
            reference: reference.into(),
            caller,
            roles,
            record,
            digest: evidence::hash(&raw),
        })
    }

    fn state_path(&self) -> String {
        format!(
            "factory/native-state/{}/{}.json",
            self.workflow.name, self.reference
        )
    }

    fn lock(&self) -> Result<fs::File, String> {
        let folder = paths::confined_join(
            &self.home.root,
            Path::new(&format!("factory/native-state/{}", self.workflow.name)),
        )?;
        fs::create_dir_all(&folder).map_err(|_| UNAVAILABLE)?;
        let file = fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(folder.join(format!("{}.lock", self.reference)))
            .map_err(|_| UNAVAILABLE)?;
        file.lock().map_err(|_| UNAVAILABLE)?;
        Ok(file)
    }

    fn run(
        &self,
        operation: &str,
        op: &str,
        input: &Map<String, Value>,
        state: &Value,
    ) -> Result<Value, String> {
        let extra = self.observe(op, input, state)?;
        let context = json!({
            "workflow": self.workflow.name,
            "ref": self.reference,
            "operation": operation,
            "op": op,
            "input": input,
            "caller": self.caller,
            "roles": self.roles,
            "members": self.record.roles,
            "data": self.record.data,
            "record": self.digest,
            "state": state,
            "now": now() / 1000,
            "policy": self.bundle.policy_hash,
            "extra": extra,
        });
        evaluate(self.workflow, &context, &self.files(op, input)?)
    }

    fn owner(&self) -> String {
        format!("{}/{}", self.workflow.name, self.reference)
    }
}

fn evaluate(
    workflow: &Workflow,
    context: &Value,
    files: &[(String, Vec<u8>)],
) -> Result<Value, String> {
    let temp = tempfile::tempdir().map_err(|_| UNAVAILABLE)?;
    let root = temp.path();
    let put = |relative: &str, body: &str| -> Result<(), String> {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|_| UNAVAILABLE)?;
        }
        fs::write(path, body).map_err(|_| UNAVAILABLE.into())
    };
    for (library, body) in LIBRARIES {
        put(library, body)?;
    }
    put("handler.py", workflow.handler)?;
    for (relative, body) in files {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|_| UNAVAILABLE)?;
        }
        fs::write(path, body).map_err(|_| UNAVAILABLE)?;
    }
    put("driver.py", DRIVER)?;
    let mut input = tempfile::tempfile().map_err(|_| UNAVAILABLE)?;
    input
        .write_all(context.to_string().as_bytes())
        .and_then(|_| input.rewind())
        .map_err(|_| UNAVAILABLE)?;
    let mut cmd = Command::new("python3");
    cmd.args(["-I", "-S", "-B"])
        .arg(root.join("driver.py"))
        .current_dir(root)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("TMPDIR", root);
    let output = crate::process::worker_output(
        cmd,
        Duration::from_secs(30),
        (MAX_STATE * 2) as usize,
        Stdio::from(input),
    )
    .map_err(|_| UNAVAILABLE)?;
    let result: Value = serde_json::from_str(&output).map_err(|_| UNAVAILABLE)?;
    if let Some(reason) = result["error"].as_str() {
        return Err(reason.into());
    }
    if !result["view"].is_object() {
        return Err(UNAVAILABLE.into());
    }
    Ok(result)
}

fn envelope(scope: &Scope, operation: &str, view: &Value) -> Value {
    json!({
        "workflow": scope.workflow.name,
        "ref": scope.reference,
        "operation": operation,
        "roles": scope.roles,
        "result": view,
    })
}

fn reference_ok(reference: &str) -> bool {
    reference.len() <= 48 && crate::skills::valid_name(reference)
}

pub(super) fn execute(
    home: &Home,
    bundle: &Bundle,
    dir: &Path,
    action: &str,
    target: Option<&str>,
    text: &str,
) -> Result<Value, String> {
    super::controller::guard(home, bundle, action)?;
    if action == "factory.onboard" {
        let workflow = target.and_then(find).ok_or(INVALID)?;
        let request: Readiness = serde_json::from_str(text).map_err(|_| INVALID)?;
        if !reference_ok(&request.reference) {
            return Err(INVALID.into());
        }
        let scope = Scope::open(home, bundle, dir, workflow, &request.reference)?;
        let state = read_json(&home.root, &scope.state_path())?;
        let result = scope.run("", "ready", &Map::new(), &state["state"])?;
        let blocked = result["view"]["blocked"].clone();
        let ready = blocked.as_array().is_some_and(Vec::is_empty);
        return Ok(json!({
            "task": workflow.name,
            "ref": request.reference,
            "ready": ready,
            "blocked": blocked,
            "missing_actions": [],
            "roles": scope.roles,
            "reads": workflow.reads,
            "writes": workflow.writes,
            "next": if workflow.writes.is_empty() { "factory.progress" } else { "factory.objective" },
            "submitted": false,
        }));
    }
    let operation = name_of(target).map_err(|_| INVALID)?;
    let request: Request = serde_json::from_str(text).map_err(|_| INVALID)?;
    let workflow = find(&request.workflow).ok_or(INVALID)?;
    if !reference_ok(&request.reference) {
        return Err(INVALID.into());
    }
    let write = action == "factory.objective";
    let allowed = if write {
        workflow.writes
    } else {
        workflow.reads
    };
    let resume = !write && request.op == "resume";
    if !resume && !allowed.contains(&request.op.as_str()) {
        return Err(INVALID.into());
    }
    let scope = Scope::open(home, bundle, dir, workflow, &request.reference)?;
    let journal_rel = format!("native/{operation}.json");
    let journal_path: PathBuf = paths::confined_join(dir, Path::new(&journal_rel))?;
    let fingerprint = evidence::hash(
        json!([
            scope.caller,
            workflow.name,
            scope.reference,
            request.op,
            request.input
        ])
        .to_string()
        .as_bytes(),
    );
    if !write {
        if resume {
            let saved = read_json(dir, &journal_rel)?;
            if saved["workflow"] != workflow.name || saved["ref"] != scope.reference {
                return Err(UNAVAILABLE.into());
            }
            if !request.input.is_empty() {
                return Err(INVALID.into());
            }
            if saved["status"] != "done" {
                return Ok(envelope(
                    &scope,
                    operation,
                    &json!({"state":"uncertain","next":"repeat the identical factory.objective request"}),
                ));
            }
            return Ok(envelope(&scope, operation, &saved["view"]));
        }
        let state = read_json(&home.root, &scope.state_path())?;
        let result = scope.run(operation, &request.op, &request.input, &state["state"])?;
        return Ok(envelope(&scope, operation, &result["view"]));
    }
    let folder = paths::confined_join(dir, Path::new("native"))?;
    fs::create_dir_all(&folder).map_err(|_| UNAVAILABLE)?;
    let caller_lock = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(folder.join("journal.lock"))
        .map_err(|_| UNAVAILABLE)?;
    caller_lock.lock().map_err(|_| UNAVAILABLE)?;
    let _lock = scope.lock()?;
    let saved = read_json(dir, &journal_rel)?;
    if !saved.is_null() {
        if saved["fingerprint"] != fingerprint {
            return Err("operation_conflict".into());
        }
        if saved["status"] == "done" {
            return Ok(envelope(&scope, operation, &saved["view"]));
        }
        if saved["record"] != scope.digest {
            return Err("stale_record".into());
        }
    }
    let key = format!("{}:{operation}", scope.caller);
    let state_rel = scope.state_path();
    let state_path = paths::confined_join(&home.root, Path::new(&state_rel))?;
    let mut stored = read_json(&home.root, &state_rel)?;
    if stored.is_null() {
        stored = json!({"state": null, "applied": {}});
    }
    let mut journal = json!({
        "workflow": workflow.name, "ref": scope.reference, "op": request.op,
        "fingerprint": fingerprint, "record": scope.digest, "status": "pending",
    });
    // A retry may need to finish its journal even when the last slot is occupied.
    let applied = stored["applied"].as_object().ok_or(UNAVAILABLE)?;
    if let Some(view) = applied.get(&key) {
        journal["status"] = json!("done");
        journal["view"] = view.clone();
        save(&journal_path, &journal)?;
        return Ok(envelope(&scope, operation, view));
    }
    if applied.len() >= 256 {
        return Err("workflow_limit".into());
    }

    let result = scope.run(operation, &request.op, &request.input, &stored["state"])?;
    let view = &result["view"];
    stored["state"] = result["state"].clone();
    stored["applied"][&key] = view.clone();

    // Refuse deterministic size failures before sealing, activating or submitting.
    // An I/O failure after apply still leaves the pending journal for recovery.
    let next_state = bounded_json(&stored)?;
    let pending = bounded_json(&journal)?;
    journal["status"] = json!("done");
    journal["view"] = view.clone();
    let completed = bounded_json(&journal)?;
    write_private(&journal_path, &pending).map_err(|_| UNAVAILABLE)?;
    for effect in result["effects"].as_array().into_iter().flatten() {
        scope.apply(effect)?;
    }
    write_private(&state_path, &next_state).map_err(|_| UNAVAILABLE)?;
    write_private(&journal_path, &completed).map_err(|_| UNAVAILABLE)?;
    Ok(envelope(&scope, operation, view))
}

/// Advertise only the workflow names this caller holds a role in.
pub(super) fn discover(home: &Home) -> Vec<&'static str> {
    let Ok(caller) = actor(home) else {
        return Vec::new();
    };
    WORKFLOWS
        .iter()
        .filter(|workflow| {
            let folder = format!("factory/native/{}", workflow.name);
            let Ok(path) = paths::confined_join(&home.root, Path::new(&folder)) else {
                return false;
            };
            fs::read_dir(path)
                .into_iter()
                .flatten()
                .flatten()
                .take(64)
                .any(|entry| {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    private_read(&home.root, &format!("{folder}/{name}"), MAX_RECORD)
                        .ok()
                        .flatten()
                        .and_then(|raw| serde_json::from_slice::<Record>(&raw).ok())
                        .is_some_and(|record| record.roles.values().any(|m| m.contains(&caller)))
                })
        })
        .map(|workflow| workflow.name)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copy(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let dest = to.join(entry.file_name());
            if entry.path().is_dir() {
                copy(&entry.path(), &dest);
            } else {
                fs::copy(entry.path(), dest).unwrap();
            }
        }
    }

    struct Device {
        _root: tempfile::TempDir,
        home: Home,
        bundle: Bundle,
    }

    impl Device {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            let home = Home::new(root.path());
            home.ensure_layout().unwrap();
            copy(
                &Path::new(env!("CARGO_MANIFEST_DIR")).join("trusted"),
                &home.vault_dir(),
            );
            fs::create_dir_all(root.path().join("factory")).unwrap();
            let bundle = crate::gate::load_vault_bundle(&home).unwrap();
            Self {
                _root: root,
                home,
                bundle,
            }
        }

        fn put(&self, relative: &str, value: &Value) {
            save(&self.home.root.join("factory").join(relative), value).unwrap();
        }

        fn call(&self, action: &str, target: &str, body: Value) -> Result<Value, String> {
            let dir = self.home.root.join("factory/installed/operator");
            super::super::execute(
                &self.home,
                &self.bundle,
                &dir,
                action,
                Some(target),
                &body.to_string(),
            )
        }
    }

    #[test]
    fn uos_n03_workflow_requests_are_strict_and_journaled() {
        let device = Device::new();
        let template = json!({"approved":true,"id":"drafted","version":"v1","repo_id":1,"change":1,
            "allowed_callers":["operator"],"isolation":"container","max_attempts":1,"repo":"app",
            "base":"a".repeat(40),"head":"b".repeat(40),"base_archive_sha256":"c".repeat(64),
            "head_archive_sha256":"d".repeat(64),"runner":"python_unittest","entry":"app.py",
            "watched":["tests/test_app.py"],"dependency_sha256":"e".repeat(64),"suite":"s","kind":"fix"});
        device.put(
            "native/check-draft/one.json",
            &json!({"roles":{"author":["operator"],"reviewer":["other"]},
                "data":{"template":template,"ticket":"Fix it.","review_seconds":60}}),
        );
        let ready = device
            .call("factory.onboard", "check-draft", json!({"ref":"one"}))
            .unwrap();
        assert_eq!(ready["ready"], true);
        assert!(!device.home.root.join("factory/native-state").exists());
        let propose = json!({"workflow":"check-draft","ref":"one","op":"propose","input":{"seconds":3,
            "cases":[{"id":"c","status":"ready","seconds":1,"pairs":[{"input":"1","expect":"2"}]}]}});
        assert_eq!(
            device
                .call("factory.progress", "p1", propose.clone())
                .unwrap_err(),
            INVALID
        );
        let mut extra = propose.clone();
        extra["caller"] = json!("other");
        assert_eq!(
            device.call("factory.objective", "p1", extra).unwrap_err(),
            INVALID
        );
        let first = device
            .call("factory.objective", "p1", propose.clone())
            .unwrap();
        assert_eq!(first["result"]["state"], "drafted");
        // Simulate a crash after the effect and before the journal completed.
        let journal = device
            .home
            .root
            .join("factory/installed/operator/native/p1.json");
        let mut saved: Value = serde_json::from_slice(&fs::read(&journal).unwrap()).unwrap();
        saved["status"] = json!("pending");
        save(&journal, &saved).unwrap();
        let resume = json!({"workflow":"check-draft","ref":"one","op":"resume"});
        assert_eq!(
            device.call("factory.progress", "p1", resume).unwrap()["result"]["state"],
            "uncertain"
        );
        assert_eq!(
            device
                .call("factory.objective", "p1", propose.clone())
                .unwrap(),
            first
        );
        let mut other = propose;
        other["input"]["seconds"] = json!(4);
        assert_eq!(
            device.call("factory.objective", "p1", other).unwrap_err(),
            "operation_conflict"
        );
        let status = json!({"workflow":"check-draft","ref":"one","op":"status"});
        assert_eq!(
            device.call("factory.progress", "s", status).unwrap()["result"]["seconds"],
            3
        );
    }

    #[test]
    fn uos_n06_pr_check_dry_run_and_single_remote_transition() {
        let device = Device::new();
        let approved = json!({"repo_id":17,"owner":"acme","name":"app","installation_id":55,"base_ref":"main","app_id":9});
        let repo = json!({"id":17,"name":"app","full_name":"acme/app","private":true,"owner":{"login":"acme"}});
        let (base, head) = ("a".repeat(40), "c".repeat(40));
        device.put(
            "native/pr-check/app.json",
            &json!({"roles":{"checker":["operator"]},
            "data":{"approved":approved,"template":{},"archives":{},"max_age":600}}),
        );
        let plan = json!({"workflow":"pr-check","ref":"app","op":"plan","input":{"number":4}});
        assert_eq!(
            device
                .call("factory.onboard", "pr-check", json!({"ref":"app"}))
                .unwrap()["ready"],
            false
        );
        let mut remote = json!({"installation":55,"observed_at":now()/1000,"checks":{},
            "pulls":{"4":{"number":4,"state":"open","base":{"ref":"main","sha":base,"repo":repo},"head":{"sha":head,"repo":repo}}}});
        device.put("native-remote/pr-check/app.json", &remote);
        let view = device.call("factory.progress", "p", plan.clone()).unwrap();
        assert_eq!(view["result"]["mode"], "dry-run");
        assert_eq!(view["result"]["archives_approved"], false);
        let mut check = plan.clone();
        check["op"] = json!("check");
        assert!(device.call("factory.objective", "c", check).is_err());
        assert!(!device
            .home
            .root
            .join("factory/installed/operator/jobs")
            .exists());

        let dir = device.home.root.join("factory/installed/operator");
        let scope = Scope::open(
            &device.home,
            &device.bundle,
            &dir,
            find("pr-check").unwrap(),
            "app",
        )
        .unwrap();
        let binding = json!({"repo_id":17,"installation_id":55,"number":4,"base_ref":"main","base":base,"head":head});
        let post = |status: &str, conclusion: Value| {
            scope.apply(&json!({"kind":"record_check","binding":binding,
            "check":{"external_id":"x","head":head,"status":status,"conclusion":conclusion}}))
        };
        post("pending", Value::Null).unwrap();
        post("completed", json!("failure")).unwrap();
        post("completed", json!("failure")).unwrap();
        assert_eq!(
            post("completed", json!("success")).unwrap_err(),
            "contradictory_remote"
        );
        remote["pulls"]["4"]["base"]["sha"] = json!("b".repeat(40));
        device.put("native-remote/pr-check/app.json", &remote);
        assert_eq!(post("pending", Value::Null).unwrap_err(), "stale_revision");
    }

    #[test]
    fn uos_n07_proposals_never_start_work() {
        let device = Device::new();
        device.put(
            "native/issue-proposal/app.json",
            &json!({"roles":{"proposer":["operator"]},
            "data":{"repo":"acme/app","program":"app","isolation":"container","max_seconds":600}}),
        );
        device.put(
            "native-remote/issue-proposal/app.json",
            &json!({"issues":{}}),
        );
        let ready = device
            .call("factory.onboard", "issue-proposal", json!({"ref":"app"}))
            .unwrap();
        assert_eq!(ready["blocked"], json!(["program_unavailable"]));
        let dir = device.home.root.join("factory/installed/operator");
        let scope = Scope::open(
            &device.home,
            &device.bundle,
            &dir,
            find("issue-proposal").unwrap(),
            "app",
        )
        .unwrap();
        let deploy = json!({"kind":"simulate_objective","request":{"program":"app","deploy":true}});
        assert_eq!(scope.apply(&deploy).unwrap_err(), UNAVAILABLE);

        let locked = "alpha==1.0\n";
        let wheel = evidence::hash(b"wheel");
        fs::create_dir_all(device.home.root.join("factory/wheels")).unwrap();
        fs::write(
            device.home.root.join(format!("factory/wheels/{wheel}.whl")),
            b"wheel",
        )
        .unwrap();
        device.put("runtime.json", &json!({"backend":"docker","image":"builder","repositories":[],"wheels":{"alpha==2.0":wheel}}));
        let scan = json!({"scanner":"s","rules_sha256":"c".repeat(64),"status":"completed","scanned_at":now()/1000-10,
            "manifest_sha256":evidence::hash(locked.as_bytes()),"findings":[{"id":"A","package":"alpha==1.0","blocking":true}]});
        device.put("native/dependency-proposal/deps.json", &json!({"roles":{"proposer":["operator"]},
            "data":{"requirements":locked,"scanner":{"id":"s","rules_sha256":"c".repeat(64)},"scan":scan,"max_age":600}}));
        let body = json!({"workflow":"dependency-proposal","ref":"deps","op":"propose","input":{"finding":"A"}});
        let view = device.call("factory.objective", "d1", body).unwrap();
        assert_eq!(view["result"]["reason"], "rescan_required");
        assert_eq!(view["result"]["release"], false);
        assert!(!dir.join("jobs").exists());
    }

    #[test]
    fn uos_n08_eligibility_requires_an_existing_objective() {
        let device = Device::new();
        let approved = json!({"repo_id":17,"owner":"acme","name":"app","installation_id":55,"base_ref":"main","app_id":9});
        let binding = json!({"repo_id":17,"installation_id":55,"number":4,"base_ref":"main","base":"a".repeat(40),"head":"c".repeat(40)});
        let policy = json!({"repo_id":17,"verifier_key":"d".repeat(64),"version":"v3","required_ci":["unit"],
            "classes":{"src/":[]},"sensitive":[],"reviewers":["owner"],"required_reviews":1,"max_age":600});
        device.put("native/review-eligibility/app.json", &json!({"roles":{"reader":["operator"]},
            "data":{"objective":"goal","program":"app","approved":approved,"binding":binding,"policy":policy}}));
        let ask = json!({"workflow":"review-eligibility","ref":"app","op":"status","input":{"objective":"goal","revision":"c".repeat(40)}});
        assert_eq!(
            device
                .call("factory.progress", "e", ask.clone())
                .unwrap_err(),
            "objective_unavailable"
        );
        assert_eq!(
            device
                .call("factory.objective", "e", ask.clone())
                .unwrap_err(),
            INVALID
        );
        device.put("installed/operator/operations/goal.json", &json!({"name":"goal","program":"app","action":"factory.objective","status":"completed"}));
        let view = device.call("factory.progress", "e", ask).unwrap();
        assert_eq!(view["result"]["decision"], "not_ready");
        assert_eq!(view["result"]["merge_authority"], false);
        assert_eq!(view["result"]["writes"], 0);
        assert!(!device.home.root.join("factory/native-state").exists());
    }

    #[test]
    fn uos_n09_study_roles_are_separate_and_seals_immutable() {
        let device = Device::new();
        let roster = json!([{"id":"t0","repo":"r","base":"a".repeat(40),"head":"b".repeat(40),"ticket":"T"}]);
        device.put(
            "native/study/one.json",
            &json!({"roles":{"author":["operator"]},
            "data":{"evidence":"synthetic","roster":roster,"replays":{}}}),
        );
        let blind = json!({"workflow":"study","ref":"one","op":"blind","input":{"study":"s1"}});
        device.call("factory.objective", "b", blind).unwrap();
        let freeze = json!({"workflow":"study","ref":"one","op":"freeze","input":{"study":"s1",
            "cases":[{"id":"t0","status":"cannot_author","seconds":1,"pairs":[]}]}});
        let frozen = device.call("factory.objective", "f", freeze).unwrap();
        let score = json!({"workflow":"study","ref":"one","op":"score","input":{"study":"s1","digest":frozen["result"]["digest"]}});
        assert_eq!(
            device.call("factory.objective", "s", score).unwrap_err(),
            "role_required"
        );
        let dir = device.home.root.join("factory/installed/operator");
        let scope = Scope::open(
            &device.home,
            &device.bundle,
            &dir,
            find("study").unwrap(),
            "one",
        )
        .unwrap();
        let other = json!({"kind":"seal","name":"frozen-s1","value":{}});
        assert_eq!(scope.apply(&other).unwrap_err(), "sealed_conflict");
    }

    fn study_before_freeze() -> (Device, Value, Value) {
        let device = Device::new();
        let roster = json!([{"id":"t0","repo":"r","base":"a".repeat(40),"head":"b".repeat(40),"ticket":"T"}]);
        device.put(
            "native/study/one.json",
            &json!({"roles":{"author":["operator"]},
            "data":{"evidence":"synthetic","roster":roster,"replays":{}}}),
        );
        device
            .call(
                "factory.objective",
                "start",
                json!({
                    "workflow":"study","ref":"one","op":"blind","input":{"study":"s1"}
                }),
            )
            .unwrap();
        let state = read_json(&device.home.root, "factory/native-state/study/one.json").unwrap();
        let freeze = json!({"workflow":"study","ref":"one","op":"freeze","input":{"study":"s1",
            "cases":[{"id":"t0","status":"cannot_author","seconds":1,"pairs":[]}]}});
        (device, state, freeze)
    }

    fn check_refused_freeze(device: Device, state: Value, freeze: Value, reason: &str) {
        device.put("native-state/study/one.json", &state);
        let folder = device.home.root.join("factory");
        for _ in 0..2 {
            assert_eq!(
                device
                    .call("factory.objective", "freeze", freeze.clone())
                    .unwrap_err(),
                reason
            );
            assert_eq!(
                read_json(&folder, "native-state/study/one.json").unwrap(),
                state
            );
            assert!(
                !folder
                    .join("native-sealed/study/one/frozen-s1.json")
                    .exists(),
                "refused operation created a sealed study"
            );
            assert!(
                !folder
                    .join("installed/operator/native/freeze.json")
                    .exists(),
                "refused operation left an uncertain journal"
            );
        }
    }

    #[test]
    fn uos_n09_full_history_refuses_before_sealing() {
        let (device, mut state, freeze) = study_before_freeze();
        for i in 1..256 {
            state["applied"][format!("operator:prior-{i}")] = json!({"stage":"blinded"});
        }
        check_refused_freeze(device, state, freeze, "workflow_limit");
    }

    #[test]
    fn uos_n09_full_state_refuses_before_sealing() {
        let (device, mut state, freeze) = study_before_freeze();
        state["applied"]["operator:prior"] = json!({"tickets":""});
        let room = MAX_STATE as usize - state.to_string().len();
        state["applied"]["operator:prior"]["tickets"] = json!("x".repeat(room));
        assert_eq!(state.to_string().len() as u64, MAX_STATE);
        check_refused_freeze(device, state, freeze, UNAVAILABLE);
    }

    #[test]
    fn uos_n09_last_history_slot_can_complete_and_reconnect() {
        let (device, mut state, freeze) = study_before_freeze();
        for i in 1..255 {
            state["applied"][format!("operator:prior-{i}")] = json!({"stage":"blinded"});
        }
        device.put("native-state/study/one.json", &state);
        let first = device
            .call("factory.objective", "freeze", freeze.clone())
            .unwrap();
        assert_eq!(first["result"]["stage"], "frozen");
        // Simulate the final journal write being interrupted after state was saved.
        let path = "installed/operator/native/freeze.json";
        let mut journal = read_json(&device.home.root.join("factory"), path).unwrap();
        journal["status"] = json!("pending");
        journal.as_object_mut().unwrap().remove("view");
        device.put(path, &journal);
        assert_eq!(
            device.call("factory.objective", "freeze", freeze).unwrap(),
            first
        );
        let resume = json!({"workflow":"study","ref":"one","op":"resume"});
        assert_eq!(
            device.call("factory.progress", "freeze", resume).unwrap(),
            first
        );
        let state = read_json(&device.home.root, "factory/native-state/study/one.json").unwrap();
        assert_eq!(state["applied"].as_object().unwrap().len(), 256);
    }

    #[test]
    fn uos_n10_comparison_is_read_only_and_bounded() {
        let device = Device::new();
        device.put("native/comparison/set.json", &json!({"roles":{"analyst":["operator"]},
            "data":{"agents":{"schema":1,"evidence":"fixture","agents":["left","right"],"attempts":[]}}}));
        let ask = json!({"workflow":"comparison","ref":"set","op":"agents"});
        let view = device.call("factory.progress", "c", ask.clone()).unwrap();
        assert_eq!(view["result"]["sample"], 0);
        assert!(!view.to_string().contains("left"));
        assert_eq!(
            device.call("factory.objective", "c", ask).unwrap_err(),
            INVALID
        );
        let missing = json!({"workflow":"comparison","ref":"set","op":"pilot"});
        assert_eq!(
            device.call("factory.progress", "c", missing).unwrap_err(),
            "comparison_unavailable"
        );
    }

    #[test]
    fn uos_n11_host_evidence_without_runtime_is_blocked() {
        let device = Device::new();
        device.put(
            "native/host-evidence/host.json",
            &json!({"roles":{"inspector":["operator"]},
            "data":{"run":{},"manifest":{},"inventory":{},"runtime":"x"}}),
        );
        let ask = json!({"workflow":"host-evidence","ref":"host","op":"status"});
        let view = device.call("factory.progress", "h", ask).unwrap();
        assert_eq!(view["result"]["evidence"], "blocked");
        assert_eq!(view["result"]["live_operations"], 0);
        assert!(view["result"]["missing"]
            .as_array()
            .unwrap()
            .contains(&json!("runtime_changed")));
    }

    #[test]
    fn uos_n14_restore_rehearsal_and_continuity_stay_disposable() {
        let device = Device::new();
        let factory = device.home.root.join("factory");
        for (scenario, refusal) in [
            ("restore", Value::Null),
            ("partial-backup", json!("partial_backup")),
            ("wrong-signer", json!("wrong_identity")),
            ("missing-approval", json!("missing_approval")),
            ("occupied-home", json!("occupied_home")),
        ] {
            device.put(
                &format!("native/restore-rehearsal/{scenario}.json"),
                &json!({"roles":{"rehearser":["operator"]},"data":{"scenario":scenario}}),
            );
            let ask = json!({"workflow":"restore-rehearsal","ref":scenario,"op":"run"});
            let view = device
                .call("factory.objective", scenario, ask.clone())
                .unwrap();
            assert_eq!(view["result"]["refusal"], refusal, "{view}");
            assert_eq!(view["result"]["reissued"], 0);
            if refusal.is_null() {
                for key in [
                    "signer_preserved",
                    "signature_readback",
                    "ledger_preserved",
                    "permissions_preserved",
                    "revoked_access_preserved",
                    "worker_storage_empty",
                ] {
                    assert_eq!(view["result"][key], true, "{key}");
                }
                assert_eq!(view["result"]["pending"], json!(["pending"]));
            }
            let mut path = ask;
            path["input"] = json!({"home":"/tmp"});
            assert_eq!(
                device.call("factory.objective", "path", path).unwrap_err(),
                INVALID
            );
        }
        assert!(!factory.join("provenance.key").exists());
        assert!(!factory.join("verification").exists());

        let (base, head) = ("a".repeat(40), "c".repeat(40));
        for (rev, bytes) in [(&base, "base"), (&head, "head")] {
            write_private(
                &factory.join(format!("sources/local-app/{rev}.tar.gz")),
                bytes,
            )
            .unwrap();
        }
        let spec = json!({"schema":1,"id":"change-17","version":"v3","repo_id":17,"change":4,
            "allowed_callers":["operator"],"isolation":"container","max_attempts":1,
            "base":{"repo":"local-app","revision":base,"archive_sha256":evidence::hash(b"base")},
            "head":{"repo":"local-app","revision":head,"archive_sha256":evidence::hash(b"head")},
            "runner":"python_unittest","entry":"app.py","watched":["tests/test_app.py"],
            "dependency_sha256":evidence::hash(b""),"suite":"s",
            "cases":[{"id":"fix","kind":"fix","input":"1","expect":"PRIVATE"}]});
        device.put("verification/change-17.json", &spec);
        let floor = json!({"id":"change-17","version":"v3","spec_sha256":evidence::hash(spec.to_string().as_bytes()),
            "engine":"container","architectures":["aarch64"],"memory_mib":1024,"cpus":1,"disk_mib":2048});
        device.put("verification-profiles/change-17.json", &floor);
        device.put(
            "runtime.json",
            &json!({"backend":"docker","image":"builder","repositories":[]}),
        );
        let request = json!({"verification":"change-17","version":"v3","isolation":"container"});
        let data = json!({"request":request,"profile_sha256":evidence::hash(floor.to_string().as_bytes()),
            "device":"edge-1","runtime_sha256":"d".repeat(64)});
        device.put(
            "native/device-continuity/one.json",
            &json!({"roles":{"reader":["operator"]},"data":data}),
        );
        let ask = |op: &str| {
            device.call(
                "factory.progress",
                "c",
                json!({"workflow":"device-continuity","ref":"one","op":op}),
            )
        };
        let stub = crate::capacity::stub_path(&device.home);
        fs::write(
            &stub,
            "arch aarch64\nram_kb 16777216\ncpu_count 8\ndisk_free_bytes 1073741824\n",
        )
        .unwrap();
        let view = ask("capacity").unwrap();
        assert!(!view.to_string().contains("PRIVATE"));
        let view = &view["result"];
        assert_eq!(view["request"], request);
        assert_eq!(view["profile"]["disk_mib"], 2048);
        assert_eq!(view["disk"]["state"], "insufficient");
        assert_eq!(view["worker_starts"], 0);
        fs::write(&stub, "").unwrap();
        let view = ask("capacity").unwrap();
        assert_eq!(view["result"]["measured"]["memory_mib"], "unknown");
        assert_eq!(view["result"]["memory"]["state"], "unknown");
        assert_eq!(ask("edge").unwrap()["result"]["state"], "missing");
        device.put(
            "native-remote/device-continuity/one.json",
            &json!({"edge":{"schema":1,"source":"recorded",
            "identity":{"device":"other","arch":"aarch64","runtime_sha256":"d".repeat(64)}}}),
        );
        let view = ask("edge").unwrap();
        assert_eq!(view["result"]["state"], "blocked");
        assert_eq!(view["result"]["blocked"][0], "device_mismatch");
        assert_eq!(view["result"]["architecture"], "unknown");
        let mut changed = floor;
        changed["disk_mib"] = json!(1);
        device.put("verification-profiles/change-17.json", &changed);
        let view = ask("capacity").unwrap();
        assert!(view["result"]["profile"].is_null());
        assert_eq!(view["result"]["blocked"][0], "verification_profile_changed");
        assert!(!factory.join("installed/operator/jobs").exists());
        assert!(!factory.join("native-state/device-continuity").exists());
    }

    #[test]
    fn uos_n15_infra_review_is_pinned_and_read_only() {
        let device = Device::new();
        let item = json!({"name":"private-db","kind":"service","capacity":{"cpu_millis":1,"memory_mib":1,"replicas":1},
            "privileges":["storage:read"],"exposure":"internal"});
        let plan = json!({"format":"useless.os/rendered-plan/v1","resources":[item]});
        let mut limit = item.clone();
        limit.as_object_mut().unwrap().remove("name");
        let pin = |v: &Value| evidence::hash(v.to_string().as_bytes());
        let manifest = json!({"schema":1,"baseline_sha256":pin(&plan),"resources":{"private-db":limit},"removals":[]});
        let setup = |candidate: &Value, owners: Value| {
            for (part, body) in [
                ("baseline", &plan),
                ("candidate", candidate),
                ("manifest", &manifest),
            ] {
                device.put(&format!("native/infra-review/one/{part}.json"), body);
            }
            device.put("native/infra-review/one.json", &json!({"roles":{"reviewer":["operator"]},"data":{
                "baseline_sha256":pin(&plan),"candidate_sha256":pin(candidate),"manifest_sha256":pin(&manifest),"owners":owners}}));
        };
        let ask = json!({"workflow":"infra-review","ref":"one","op":"review"});
        let read = || device.call("factory.progress", "r", ask.clone());
        setup(&plan, json!({"private-db":"team"}));
        assert_eq!(read().unwrap()["result"]["decision"], "unchanged");
        assert_eq!(
            device
                .call("factory.objective", "r", ask.clone())
                .unwrap_err(),
            INVALID
        );
        setup(
            &json!({"format":"useless.os/rendered-plan/v1","resources":[]}),
            json!({"private-db":"team"}),
        );
        let view = read().unwrap();
        assert_eq!(view["result"]["decision"], "blocked");
        assert_eq!(view["result"]["reasons"][0]["resource"], "resource-1");
        assert!(!view.to_string().contains("private-db"));
        setup(&plan, json!({"private-db":["a","b"]}));
        assert_eq!(read().unwrap()["result"]["refusal"], "ambiguous_ownership");
        device.put("native/infra-review/one/candidate.json", &json!({}));
        assert_eq!(read().unwrap_err(), "stale_record");
        assert!(!device.home.root.join("factory/native-state").exists());
    }

    #[test]
    fn uos_n16_workflow_table_matches_the_task_catalog() {
        let tasks: BTreeMap<String, Value> =
            serde_json::from_str(include_str!("../tasks.json")).unwrap();
        let listed: Vec<&str> = tasks
            .iter()
            .filter(|(_, t)| t["onboard_scope"] == "workflow")
            .map(|(n, _)| n.as_str())
            .collect();
        let mut table: Vec<&str> = WORKFLOWS.iter().map(|w| w.name).collect();
        table.sort_unstable();
        assert_eq!(listed, table);
        for w in WORKFLOWS {
            let actions = tasks[w.name]["actions"].as_array().unwrap();
            assert_eq!(
                actions.contains(&json!("factory.objective")),
                !w.writes.is_empty(),
                "{}",
                w.name
            );
            assert!(!w.reads.is_empty());
            for op in w.reads {
                assert!(!w.writes.contains(op) && *op != "resume" && *op != "ready");
                let body = json!({"workflow":w.name,"ref":"x","op":op}).to_string();
                assert!(handles("factory.progress", Some("o"), &body));
            }
        }
    }
}
