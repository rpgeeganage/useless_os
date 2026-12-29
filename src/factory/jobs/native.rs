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
    libraries: &'static [&'static str],
}

const WORKFLOWS: &[Workflow] = &[Workflow {
    name: "check-draft",
    reads: &["status"],
    writes: &["propose", "request-review", "decide", "withdraw"],
    libraries: &["examples/factory/acceptance.py"],
}];

const LIBRARIES: &[(&str, &str)] = &[(
    "examples/factory/acceptance.py",
    include_str!("../../../examples/factory/acceptance.py"),
)];

const DRIVER: &str = include_str!("native/driver.py");
const HANDLERS: &[(&str, &str)] = &[("check-draft", include_str!("native/check_draft.py"))];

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

fn save(path: &Path, value: &Value) -> Result<(), String> {
    let text = value.to_string();
    if text.len() as u64 > MAX_STATE {
        return Err(UNAVAILABLE.into());
    }
    write_private(path, &text).map_err(|_| UNAVAILABLE.into())
}

struct Scope<'a> {
    home: &'a Home,
    bundle: &'a Bundle,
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
        evaluate(self.workflow, &context)
    }

    fn observe(
        &self,
        _op: &str,
        _input: &Map<String, Value>,
        _state: &Value,
    ) -> Result<Value, String> {
        Ok(json!({}))
    }

    fn apply(&self, effect: &Value) -> Result<(), String> {
        match effect["kind"].as_str() {
            Some("activate_check") => {
                let lease = json!({"record": self.digest, "policy": self.bundle.policy_hash,
                    "expires": effect["expires"]});
                verification::activate(self.home, &effect["spec"], &self.owner(), &lease)
            }
            Some("withdraw_check") => verification::withdraw(
                self.home,
                effect["id"].as_str().ok_or(UNAVAILABLE)?,
                &self.owner(),
            ),
            _ => Err(UNAVAILABLE.into()),
        }
    }

    fn owner(&self) -> String {
        format!("{}/{}", self.workflow.name, self.reference)
    }
}

fn evaluate(workflow: &Workflow, context: &Value) -> Result<Value, String> {
    let temp = tempfile::tempdir().map_err(|_| UNAVAILABLE)?;
    let root = temp.path();
    let put = |relative: &str, body: &str| -> Result<(), String> {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|_| UNAVAILABLE)?;
        }
        fs::write(path, body).map_err(|_| UNAVAILABLE.into())
    };
    for library in workflow.libraries {
        let (_, body) = LIBRARIES
            .iter()
            .find(|(name, _)| name == library)
            .ok_or(UNAVAILABLE)?;
        put(library, body)?;
    }
    let (_, handler) = HANDLERS
        .iter()
        .find(|(name, _)| *name == workflow.name)
        .ok_or(UNAVAILABLE)?;
    put("handler.py", handler)?;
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
        let scope = Scope::open(home, bundle, workflow, &request.reference)?;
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
    let scope = Scope::open(home, bundle, workflow, &request.reference)?;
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
    let view = if let Some(applied) = stored["applied"].get(&key).cloned() {
        applied
    } else {
        let result = scope.run(operation, &request.op, &request.input, &stored["state"])?;
        save(&journal_path, &journal)?;
        for effect in result["effects"].as_array().into_iter().flatten() {
            scope.apply(effect)?;
        }
        stored["state"] = result["state"].clone();
        let applied = stored["applied"].as_object_mut().ok_or(UNAVAILABLE)?;
        if applied.len() >= 256 {
            return Err("workflow_limit".into());
        }
        applied.insert(key, result["view"].clone());
        save(&state_path, &stored)?;
        result["view"].clone()
    };
    journal["status"] = json!("done");
    journal["view"] = view.clone();
    save(&journal_path, &journal)?;
    Ok(envelope(&scope, operation, &view))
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
}
