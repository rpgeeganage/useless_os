//! Agent-facing installation. A role is caller-supplied task context. Executable
//! authority comes from device approvals, outside all caller workspaces.
mod docker;
mod jobs;
pub use jobs::controller::Package;
mod managed;
mod openshell;

/// A requirement on a single job, never a client-supplied runtime configuration.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Isolation {
    #[default]
    Managed,
    Container,
    Gateway,
    Microvm,
    Gvisor,
}

impl Isolation {
    fn is_default(&self) -> bool {
        *self == Self::Managed
    }

    fn scope(self, home: &Home) -> Home {
        let mut scoped = home.clone();
        scoped.factory_isolation = self;
        scoped
    }
}
mod solve;
use crate::{bundle::Bundle, caller, paths, runtime::Runtime, state::Home};
pub(crate) use jobs::controller::supervise;
pub(crate) use jobs::metrics::prometheus;
pub(crate) use jobs::telemetry::retry as retry_telemetry;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

pub(crate) fn runtime_kind(home: &Home) -> Option<&'static str> {
    managed::backend(home).ok().map(|kind| match kind {
        managed::Backend::Openshell => "openshell",
        managed::Backend::Docker => "docker",
        managed::Backend::Kata => "kata",
        managed::Backend::Gvisor => "gvisor",
    })
}

pub(crate) const OPERATOR_ACTIONS: &[&str] = &["factory.monitor", "factory.intervene"];

pub const ACTIONS: &[&str] = &[
    "factory.metrics",
    "factory.negotiate",
    "factory.objective",
    "factory.progress",
    "factory.memory",
    "factory.schedule",
    "factory.rollout",
    "factory.onboard",
    "factory.discover",
    "factory.execute",
    "factory.resume",
    "factory.event",
    "factory.artifacts",
    "factory.publish",
    "factory.plan",
    "factory.solve",
    "factory.prepare",
    "factory.submit",
    "factory.status",
    "factory.jobs",
    "factory.cancel",
    "factory.install",
    "factory.list",
    "factory.build",
    "factory.test",
    "factory.run",
    "factory.remove",
];

pub const SANDBOX_ACTIONS: &[&str] = &[
    "sandbox.status",
    "sandbox.create",
    "sandbox.remove",
    "sandbox.run",
];

// A model can delegate a disposable job while the device retains control
// of the individual build, deployment and cleanup operations.
pub(crate) const DELEGATED: &[&str] = &[
    "factory.metrics",
    "factory.negotiate",
    "factory.objective",
    "factory.progress",
    "factory.memory",
    "factory.schedule",
    "factory.rollout",
    "factory.onboard",
    "factory.discover",
    "factory.execute",
    "factory.resume",
    "factory.event",
    "factory.artifacts",
    "factory.solve",
    "factory.prepare",
    "factory.submit",
    "factory.status",
    "factory.jobs",
    "factory.cancel",
    "sandbox.run",
];

pub(crate) fn mutates(action: &str) -> bool {
    matches!(
        action,
        "factory.install"
            | "factory.objective"
            | "factory.rollout"
            | "factory.memory"
            | "factory.schedule"
            | "factory.execute"
            | "factory.resume"
            | "factory.event"
            | "factory.publish"
            | "factory.solve"
            | "factory.prepare"
            | "factory.submit"
            | "factory.cancel"
            | "factory.intervene"
            | "sandbox.run"
            | "factory.run"
            | "factory.remove"
            | "factory.build"
            | "factory.test"
            | "sandbox.create"
            | "sandbox.remove"
    )
}

#[derive(Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Source {
    Project(managed::Project),
    Role {
        skill: String,
    },
    Worker {
        repo: String,
        revision: String,
        backend: Backend,
    },
}

#[derive(Serialize, Deserialize, Copy, Clone, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Backend {
    Native,
    Openshell,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Recipe {
    repo: String,
    revision: String,
    backend: Backend,
    architecture: Option<String>,
    sha256: Option<String>,
    sandbox: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Installed {
    source: Source,
    approval: Option<String>,
}

const MAX_TEXT: usize = 16 * 1024;
const MAX_WORKER: u64 = 128 * 1024 * 1024;
const MAX_AGENTS: usize = 32;

fn error(err: impl std::fmt::Display) -> String {
    err.to_string()
}

fn directory(home: &Home) -> Result<PathBuf, String> {
    let scope = match caller::current_caller() {
        Some(id) if caller::safe_id(&id) => format!("caller-{id}"),
        Some(_) => return Err("invalid enrollment".into()),
        None => "operator".into(),
    };
    paths::confined_join(&home.root, Path::new(&format!("factory/installed/{scope}")))
}

fn name_of(target: Option<&str>) -> Result<&str, String> {
    target
        .filter(|s| crate::skills::valid_name(s))
        .ok_or_else(|| "supply an agent name in lowercase kebab case".into())
}

fn load(dir: &Path, name: &str) -> Result<Installed, String> {
    let file = paths::open_read(dir, Path::new(&format!("{name}.json")))
        .map_err(|_| "agent is not installed for this caller".to_string())?;
    serde_json::from_reader(file.take((MAX_TEXT * 2) as u64)).map_err(error)
}

fn list(dir: &Path) -> Result<Vec<Value>, String> {
    let mut agents = Vec::new();
    if dir.exists() {
        for entry in fs::read_dir(dir).map_err(error)? {
            let path = entry.map_err(error)?.path();
            if path.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            let name = name_of(path.file_stem().and_then(|s| s.to_str()))?;
            agents.push(match load(dir, name)?.source {
                Source::Project(project) =>json!({"name":name,"kind":"project","source":project}),
                Source::Role { .. } => json!({"name":name, "kind":"role"}),
                Source::Worker {repo,revision,backend} => json!({"name":name, "kind":"worker","repo":repo,"revision":revision,"backend":backend}),
            });
        }
        agents.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    }
    Ok(agents)
}

fn architecture() -> String {
    crate::deploy::normalize_architecture(std::env::consts::ARCH)
}

fn openshell() -> Option<PathBuf> {
    executable("openshell")
}
fn executable(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}

fn catalog(home: &Home, name: &str, suffix: &str) -> Result<PathBuf, String> {
    paths::confined_join(
        &home.root,
        Path::new(&format!("factory/catalog/{name}.{suffix}")),
    )
}

// Re-read the actual bytes, including for a same-size replacement. Planning
// never writes sidecar caches into the operator's catalog.
fn digest(path: &Path) -> Result<String, String> {
    let mut hash = Sha256::new();
    let mut file = fs::File::open(path).map_err(error)?.take(MAX_WORKER + 1);
    if std::io::copy(&mut file, &mut hash).map_err(error)? > MAX_WORKER {
        return Err("worker_unavailable".into());
    }
    Ok(hex::encode(hash.finalize()))
}

fn read_recipe(home: &Home, name: &str) -> Result<Recipe, String> {
    let path = catalog(home, name, "json")?;
    if !path.is_file() {
        return Err("approval_required".into());
    }
    serde_json::from_reader(fs::File::open(path).map_err(error)?.take(MAX_TEXT as u64))
        .map_err(|_| "invalid_catalog_entry".into())
}

// The short form can discover a catalog binding. Installing always requires
// the caller to select an explicit revision and execution backend.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Lookup {
    repo: String,
}

fn lookup(home: &Home, name: &str, repo: &str) -> Value {
    match read_recipe(home, name) {
        Ok(item) if item.repo == repo => json!({"status":"source_found","name":name,
            "source":{"repo":repo,"revision":item.revision,"backend":item.backend},
            "next":"Confirm the revision and backend, then pass source as JSON text to factory.plan."}),
        _ => managed::lookup(home, repo).unwrap_or_else(|| {
            json!({"status":"approval_required","name":name,
            "next":"Request a reviewed repository worker in the device catalog, then plan again."})
        }),
    }
}

fn recipe(home: &Home, name: &str, source: &Source) -> Result<Recipe, String> {
    let Source::Worker {
        repo,
        revision,
        backend,
    } = source
    else {
        return Err("worker required".into());
    };
    let item = read_recipe(home, name)?;
    if *repo != item.repo || *revision != item.revision || *backend != item.backend {
        return Err("approval_required".into());
    }
    match backend {
        Backend::Native => {
            if item.sandbox.is_some()
                || !item
                    .sha256
                    .as_ref()
                    .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                return Err("invalid_catalog_entry".into());
            }
            if item
                .architecture
                .as_deref()
                .map(crate::deploy::normalize_architecture)
                != Some(architecture())
            {
                return Err("architecture_mismatch".into());
            }
            let file = catalog(home, name, "worker")?;
            if !file.is_file() || fs::metadata(&file).map_err(error)?.len() > MAX_WORKER {
                return Err("worker_unavailable".into());
            }
            if digest(&file)? != item.sha256.as_deref().unwrap_or_default() {
                return Err("digest_mismatch".into());
            }
        }
        Backend::Openshell => {
            if item.sha256.is_some()
                || item.architecture.is_some()
                || !item
                    .sandbox
                    .as_deref()
                    .is_some_and(crate::skills::valid_name)
            {
                return Err("invalid_catalog_entry".into());
            }
            if openshell().is_none() {
                return Err("backend_unavailable".into());
            }
        }
    }
    Ok(item)
}

fn fingerprint(recipe: &Recipe) -> Result<String, String> {
    Ok(hex::encode(Sha256::digest(
        serde_json::to_vec(recipe).map_err(error)?,
    )))
}

fn plan(
    home: &Home,
    bundle: &Bundle,
    name: &str,
    text: &str,
) -> Result<(Value, Option<Installed>), String> {
    let source: Source = serde_json::from_str(text)
        .map_err(|_| "supply skill or repo with revision and backend. Managed projects also need build set to python, make, rust, go or node".to_string())?;
    let dir = directory(home)?;
    if !matches!(source, Source::Project(_)) && dir.join(format!("{name}.box")).exists() {
        return Err("sandbox_name_reserved".into());
    }
    let (kind, approval) = match &source {
        Source::Project(project) => {
            return managed::plan(home, bundle, &dir, name, project.clone())
        }
        Source::Role { skill } => {
            crate::skills::validate_role(skill, name)?;
            ("role", None)
        }
        Source::Worker {
            repo,
            revision,
            backend,
        } => {
            if !repo.strip_prefix("https://").is_some_and(|url| {
                url.split_once('/')
                    .is_some_and(|(host, path)| !host.is_empty() && !path.is_empty())
            }) || repo.contains(['@', '?', '#'])
                || repo.contains(char::is_whitespace)
                || revision.trim().is_empty()
                || revision.len() > 128
            {
                return Err(
                    "supply an HTTPS repository without credentials and a reviewed revision".into(),
                );
            }
            let item = match recipe(home, name, &source) {
                Ok(item) => item,
                Err(status) => {
                    return Ok((
                        json!({"name":name,"status":status,"backend":backend,"architecture":architecture(),
                    "next":"Request a matching device catalog entry for this repository, revision and backend, then plan again."}),
                        None,
                    ))
                }
            };
            ("worker", Some(fingerprint(&item)?))
        }
    };
    let result = json!({"status":"ready","name":name,"kind":kind,"next":"factory.install",
        "model":crate::provider::active_mode(home,bundle),"architecture":architecture(),
        "requires_model":kind=="role", "backend":match &source {Source::Worker{backend,..}=>Some(backend),_=>None}});
    Ok((result, Some(Installed { source, approval })))
}

pub(crate) fn execute(
    home: &Home,
    bundle: &Bundle,
    action: &str,
    target: Option<&str>,
    text: Option<&str>,
) -> Result<String, String> {
    let dir = directory(home)?;
    let text = text.unwrap_or_default();
    if text.len() > MAX_TEXT {
        return Err("factory input exceeds 16 KiB".into());
    }
    if OPERATOR_ACTIONS.contains(&action) {
        if home.guest.is_some() || caller::current_caller().is_some() {
            return Err("operator_only".into());
        }
        if action == "factory.intervene"
            && !(matches!(text, "cancel" | "cleanup") || text.starts_with('{'))
        {
            return Err("explicit_operator_action_required".into());
        }
        return jobs::monitor::execute(home, bundle, action, target, text).map(|v| v.to_string());
    }
    if matches!(action, "factory.execute" | "factory.event")
        && serde_json::from_str::<Value>(text).is_ok_and(|v| {
            v.get("program").is_some()
                || v.get("baseline").is_some()
                || v.get("deadline_ms").is_some()
        })
    {
        return Err("controller_fields_reserved".into());
    }
    if DELEGATED.contains(&action) || action == "factory.publish" {
        return jobs::execute(home, bundle, &dir, action, target, text).map(|v| v.to_string());
    }
    if mutates(action) && target.is_some_and(jobs::reserved) {
        return Err("reserved_job_sandbox".into());
    }
    let _guard = if mutates(action) {
        // The web listener and direct CLI can share the same device home.
        let lock = paths::open_append(&home.root, Path::new("factory.lock"))?;
        lock.try_lock()
            .map_err(|_| "another factory operation is running")?;
        Some(lock)
    } else {
        None
    };
    step(home, bundle, &dir, action, target, text)
}

// Manual mutations hold the exclusive device lock. Jobs hold a shared
// device lock plus an exclusive worker slot and enrollment lane.
fn step(
    home: &Home,
    bundle: &Bundle,
    dir: &Path,
    action: &str,
    target: Option<&str>,
    text: &str,
) -> Result<String, String> {
    if SANDBOX_ACTIONS.contains(&action) || matches!(action, "factory.build" | "factory.test") {
        return managed::execute(home, bundle, dir, action, target, text).map(|v| v.to_string());
    }
    if action == "factory.plan" && text.trim().is_empty() {
        return Ok(json!({"status":"source_required","message":"Show me a SKILL.md file or a repository.",
            "next":"Call factory.plan with target set to the agent name and text set to one JSON string.",
            "sources":[{"skill":"full SKILL.md including name and description"},{"repo":"https://host/team/project","revision":"reviewed-ref","backend":"native"}],
            "architecture":architecture(),"model":crate::provider::active_mode(home,bundle),
            "backends":["native","openshell","docker","kata","gvisor"],"managed_backend":managed::backend(home).ok(),"lookup":"Supply only repo to find a reviewed revision and backend.",
            "openshell_cli_present":openshell().is_some(),"docker_cli_present":executable("docker").is_some(),"native_sandbox":false,
            "requires_catalog_approval":"prebuilt workers","sandbox":"Call sandbox.status to check the device runtime and use its backend. Managed builds require a device-approved repository.",
            "project":{"repo":"https://github.com/owner/project","revision":"full commit ID","backend":managed::backend(home).ok(),"build":"python"},
            "workflows":"Use factory.discover for approved pipelines. Ask factory.execute for a verified change or factory.event for diagnosis. Collect signed evidence with factory.artifacts.",
            "autonomous":{"factory.negotiate":"List programs or simulate objective JSON for the selected target. Inspect plan, lifecycle, environment and storage_ready. Send its program_sha256 with factory.objective. Track factory.progress with optional wait_seconds text. Send factory.cancel with text objective to cancel the operation and its children. Use factory.rollout for checks, invocations, service routes and authorized backup slots. Use factory.schedule for recurring work, factory.metrics for gauges and factory.memory for scoped decisions.","factory.onboard":"Target a task to check readiness. Request isolation in JSON text and repeat it unchanged on the job. Options are managed, container, gateway, gvisor and microvm.",
            "factory.solve":"When generate_python is enabled, supply goal, unittest tests, expect and optional input. Returns checked Python source after up to two attempts.",
            "factory.prepare":"Inspect an approved repo and revision in the selected runtime. Read preparation on factory.status. Inspect prepare_options, adaptation and onboarding before requesting owner approval.",
            "factory.submit":"Supply a unique job target and JSON text with source (the project above), task, and optional expect. For tests alone use source and test_only true without task or expect. A verification check uses only verification, version and the discovered isolation. The device cleans up.",
            "sandbox.run":"Supply a unique target and JSON text with python or language (node, rust, go) and code, optional input, tests and expect. Check factory.onboard for enabled languages. A permitted session accepts ttl_seconds and max_runs on creation or id on reuse.",
            "example":{"tool":"sandbox.run","args":{"target":"answer-demo","text":json!({"python":"print(6 * 7)","expect":"42"}).to_string()}},
            "poll":"Call factory.status with the same target and a fresh call ID. For interrupted jobs marked resumable, use factory.resume to recheck the saved change. Use factory.cancel to discard it and request cleanup."},
            "steps":["sandbox.create","factory.build","factory.test","factory.install","factory.run","factory.remove","sandbox.remove"]}).to_string());
    }
    if action == "factory.list" {
        return Ok(json!({"agents":list(dir)?}).to_string());
    }
    let name = name_of(target)?;
    if action == "factory.plan" {
        if let Ok(query) = serde_json::from_str::<Lookup>(text) {
            return Ok(lookup(home, name, &query.repo).to_string());
        }
    }
    let record = paths::confined_join(dir, Path::new(&format!("{name}.json")))?;
    let response = match action {
        "factory.plan" | "factory.install" => {
            let (mut result, install) = plan(home, bundle, name, text)?;
            if record.exists() && install.is_some() {
                result["status"] = json!("already_installed");
                result["next"] = json!("factory.list");
            } else if let (Some(agent), "factory.install") = (install, action) {
                if list(dir)?.len() >= MAX_AGENTS {
                    return Err("remove an agent before installing another".into());
                }
                fs::create_dir_all(dir).map_err(error)?;
                let mut file = tempfile::NamedTempFile::new_in(dir).map_err(error)?;
                serde_json::to_writer(&mut file, &agent).map_err(error)?;
                file.persist_noclobber(record).map_err(error)?;
                result["status"] = json!("installed");
                result["next"] = json!("factory.run");
            }
            result
        }
        "factory.remove" => {
            fs::remove_file(record).map_err(error)?;
            json!({"status":"removed","name":name})
        }
        "factory.run" if text.trim().is_empty() => return Err("supply task text".into()),
        "factory.run" => {
            let installed = load(dir, name)?;
            match installed.source {
                Source::Role { .. } => {
                    json!({"status":"delegation_required","next":"SendMessage","path":"/a2a",
                    "message":{"role":"ROLE_USER","metadata":{"useless":{"agent":name}},"parts":[{"text":text}]}})
                }
                Source::Project(ref project) => managed::run(
                    home,
                    dir,
                    name,
                    project,
                    installed.approval.as_deref(),
                    text,
                )?,
                Source::Worker { .. } => {
                    let item = recipe(home, name, &installed.source)?;
                    if Some(fingerprint(&item)?) != installed.approval {
                        return Err("approval changed, remove and reinstall the worker".into());
                    }
                    run(home, name, &item, text)?
                }
            }
        }
        _ => return Err("unknown factory action".into()),
    };
    Ok(response.to_string())
}

// The role is user context on a regular A2A turn. It never becomes a signed
// skill, a system prompt, an executable, or an additional grant.
pub(crate) fn role_prompt(runtime: &Runtime, name: &str, task: &str) -> Result<String, String> {
    let bundle = runtime.current_bundle().map_err(error)?;
    if !crate::rights::allows(
        &runtime.home,
        &bundle.policy,
        crate::rights::Actor::RemoteBody,
        "factory.run",
    ) {
        return Err("factory.run is unavailable".into());
    }
    let Source::Role { skill } = load(&directory(&runtime.home)?, name_of(Some(name))?)?.source
    else {
        return Err("use factory.run for a repository worker".into());
    };
    let body = crate::skills::validate_role(&skill, name)?;
    Ok(format!(
        "Requested role {name}:\n{}\n\nTask:\n{task}",
        body.trim()
    ))
}

fn sandbox_command(cli: PathBuf, sandbox: &str) -> Result<Command, String> {
    name_of(Some(sandbox))?;
    let mut cmd = Command::new(cli);
    cmd.env_clear();
    if let Some(home) = std::env::var_os("HOME") {
        cmd.env("HOME", home);
    }
    cmd.args([
        "sandbox",
        "exec",
        "--no-login-shell",
        "-n",
        sandbox,
        "--",
        "/workspace/worker",
    ]);
    Ok(cmd)
}

fn run(home: &Home, name: &str, item: &Recipe, text: &str) -> Result<Value, String> {
    let work = tempfile::tempdir_in(home.root.join("factory")).map_err(error)?;
    let mut command = match item.backend {
        Backend::Native => {
            let worker = work.path().join("worker");
            let mut source = fs::File::open(catalog(home, name, "worker")?)
                .map_err(error)?
                .take(MAX_WORKER + 1);
            let size = std::io::copy(&mut source, &mut fs::File::create(&worker).map_err(error)?)
                .map_err(error)?;
            if size > MAX_WORKER || digest(&worker)? != item.sha256.as_deref().unwrap_or_default() {
                return Err("digest_mismatch".into());
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&worker, fs::Permissions::from_mode(0o700)).map_err(error)?;
            }
            let mut cmd = Command::new(worker.canonicalize().map_err(error)?);
            cmd.env_clear().env("HOME", work.path());
            cmd
        }
        Backend::Openshell => sandbox_command(
            openshell().ok_or("backend_unavailable")?,
            item.sandbox.as_deref().ok_or("sandbox required")?,
        )?,
    };
    command
        .current_dir(work.path())
        .env("PATH", "/usr/bin:/bin");
    let mut input = tempfile::tempfile().map_err(error)?;
    input.write_all(text.as_bytes()).map_err(error)?;
    input.rewind().map_err(error)?;
    match crate::process::run_with_input(command, Duration::from_secs(30), 32 * 1024, input.into())
    {
        Ok(output) => Ok(json!({"status":"completed","backend":item.backend,"output":output})),
        Err(message) => Ok(json!({"status":"failed","backend":item.backend,"error":message})),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_mixed_sources_unknown_commands_and_unsafe_names() {
        for source in [
            r#"{"skill":"test","command":"test"}"#,
            r#"{"repo":"https://example.org/repo","revision":"a","backend":"native","skill":"test"}"#,
            r#"{"repo":"https://example.org/repo","revision":"a","backend":"shell"}"#,
        ] {
            assert!(serde_json::from_str::<Source>(source).is_err());
        }
        for name in ["", "../agent", "-x", "two words", "/tmp", "a.b"] {
            assert!(name_of(Some(name)).is_err());
        }
        assert!(
            crate::skills::validate_role("---\nname: a\ndescription: x\n---\nrole", "b").is_err()
        );
        assert!(crate::skills::validate_role("---\nname: a\ndescription: x\n---\n", "a").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn openshell_adapter_sends_task_only_on_stdin() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let cli = dir.path().join("openshell");
        fs::write(&cli, b"#!/bin/sh\nprintf '%s\\n' \"$@\"\n/bin/cat\n").unwrap();
        fs::set_permissions(&cli, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(sandbox_command(cli.clone(), "--override").is_err());
        let cmd = sandbox_command(cli, "build-box").unwrap();
        let mut input = tempfile::tempfile().unwrap();
        input.write_all(b"task with spaces").unwrap();
        input.rewind().unwrap();
        let output =
            crate::process::run_with_input(cmd, Duration::from_secs(5), 1024, input.into())
                .unwrap();
        assert_eq!(output,"sandbox\nexec\n--no-login-shell\n-n\nbuild-box\n--\n/workspace/worker\ntask with spaces");
    }

    #[cfg(unix)]
    #[test]
    fn catalog_and_roles_stay_outside_caller_workspaces() {
        let root = tempfile::tempdir().unwrap();
        let home = Home::new(root.path().to_path_buf());
        let external = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(external.path(), root.path().join("factory")).unwrap();
        assert!(catalog(&home, "demo", "worker").is_err());
        assert!(directory(&home).is_err());
    }
}
