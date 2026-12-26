//! Lifecycle for agent runtimes staged on the local machine.
//!
//! Deployments are deliberately separate from Useless OS guest agents. A
//! deployment is an ordinary process selected by a manifest. The executable
//! must already be staged below `home/deployments/artifacts`, so this module
//! never evaluates a shell command or downloads an unverified program.

use crate::state::Home;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const MAX_LOG_BYTES: usize = 32 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeploymentManifest {
    pub name: String,
    pub runtime: String,
    /// `agent` is an interactive or worker runtime. `service` is a long-lived
    /// application component. Both are supervised locally by the same backend.
    #[serde(default = "default_kind")]
    pub kind: String,
    /// Optional target architecture such as `arm64`/`aarch64` or
    /// `amd64`/`x86_64`. A supplied value must match this Useless OS host.
    #[serde(default)]
    pub architecture: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub workspace: Option<String>,
    #[serde(default = "default_start")]
    pub start: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct DeploymentStatus {
    name: String,
    runtime: String,
    #[serde(default = "default_kind")]
    kind: String,
    #[serde(default)]
    architecture: Option<String>,
    state: String,
    pid: Option<u32>,
    command: String,
    workspace: String,
    version: Option<String>,
}

fn default_start() -> bool {
    true
}

fn default_kind() -> String {
    "agent".into()
}

pub fn execute(
    home: &Home,
    action: &str,
    target: Option<&str>,
    text: Option<&str>,
) -> Result<String, String> {
    match action {
        "agent.deploy" => deploy(home, target, text),
        "agent.list" => list(home),
        "agent.status" => status(home, target),
        "agent.stop" => stop(home, target),
        "agent.restart" => restart(home, target),
        "agent.remove" => remove(home, target),
        "agent.logs" => logs(home, target, text),
        _ => Err(format!("unsupported deployment action {action}")),
    }
}

fn deploy(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    let manifest: DeploymentManifest = serde_json::from_str(text.unwrap_or(""))
        .map_err(|err| format!("deployment manifest is invalid: {err}"))?;
    let name = target.unwrap_or(manifest.name.as_str());
    validate_name(name)?;
    if manifest.name != name {
        return Err("manifest name must match the deployment target".into());
    }
    validate_runtime(&manifest.runtime)?;
    validate_kind(&manifest.kind)?;
    validate_architecture(manifest.architecture.as_deref())?;
    // A rejected handoff must leave the running service's restart manifest intact.
    if read_status(home, name)?
        .and_then(|status| status.pid)
        .is_some_and(pid_alive)
    {
        return Err(format!("deployment {name} is already running"));
    }
    let command = resolve_command(home, name, &manifest.command)?;
    let workspace = resolve_workspace(home, name, manifest.workspace.as_deref())?;
    let dir = instance_dir(home, name);
    fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
    let manifest_path = dir.join("manifest.json");
    write_json(&manifest_path, &manifest)?;

    if manifest.start {
        let pid = spawn(&command, &manifest, &workspace, &dir)?;
        write_status(
            &dir,
            &DeploymentStatus {
                name: name.into(),
                runtime: manifest.runtime.clone(),
                kind: manifest.kind.clone(),
                architecture: current_architecture(manifest.architecture.as_deref()),
                state: "running".into(),
                pid: Some(pid),
                command: command.to_string_lossy().into_owned(),
                workspace: workspace.to_string_lossy().into_owned(),
                version: manifest.version.clone(),
            },
        )?;
        Ok(format!("deployed {} pid {}", name, pid))
    } else {
        write_status(
            &dir,
            &DeploymentStatus {
                name: name.into(),
                runtime: manifest.runtime,
                kind: manifest.kind,
                architecture: current_architecture(manifest.architecture.as_deref()),
                state: "prepared".into(),
                pid: None,
                command: command.to_string_lossy().into_owned(),
                workspace: workspace.to_string_lossy().into_owned(),
                version: manifest.version,
            },
        )?;
        Ok(format!("prepared {name}"))
    }
}

fn list(home: &Home) -> Result<String, String> {
    let root = instances_dir(home);
    if !root.exists() {
        return Ok("[]".into());
    }
    let mut rows = Vec::new();
    for entry in fs::read_dir(root).map_err(|err| err.to_string())? {
        let entry = entry.map_err(|err| err.to_string())?;
        if !entry.file_type().map_err(|err| err.to_string())?.is_dir() {
            continue;
        }
        if let Some(status) = read_status(home, &entry.file_name().to_string_lossy())? {
            rows.push(refresh(status));
        }
    }
    rows.sort_by(|a, b| a.name.cmp(&b.name));
    serde_json::to_string_pretty(&rows).map_err(|err| err.to_string())
}

fn status(home: &Home, target: Option<&str>) -> Result<String, String> {
    let name = required_target(target)?;
    validate_name(name)?;
    let status =
        read_status(home, name)?.ok_or_else(|| format!("deployment {name} was not found"))?;
    serde_json::to_string_pretty(&refresh(status)).map_err(|err| err.to_string())
}

fn stop(home: &Home, target: Option<&str>) -> Result<String, String> {
    let name = required_target(target)?;
    validate_name(name)?;
    let dir = instance_dir(home, name);
    let mut status =
        read_status(home, name)?.ok_or_else(|| format!("deployment {name} was not found"))?;
    if let Some(pid) = status.pid {
        if pid_alive(pid) {
            if let Some(command_line) = process_command(pid) {
                if !command_line.contains(&status.command) {
                    return Err(format!("deployment {name} pid is not its recorded command"));
                }
                unsafe {
                    libc::kill(pid as i32, libc::SIGTERM);
                }
            }
        }
    }
    status.pid = None;
    status.state = "stopped".into();
    write_status(&dir, &status)?;
    Ok(format!("stopped {name}"))
}

fn restart(home: &Home, target: Option<&str>) -> Result<String, String> {
    let name = required_target(target)?;
    validate_name(name)?;
    let dir = instance_dir(home, name);
    let manifest: DeploymentManifest = read_json(&dir.join("manifest.json"))?;
    validate_runtime(&manifest.runtime)?;
    validate_kind(&manifest.kind)?;
    validate_architecture(manifest.architecture.as_deref())?;
    let command = resolve_command(home, name, &manifest.command)?;
    let workspace = resolve_workspace(home, name, manifest.workspace.as_deref())?;
    stop(home, Some(name))?;
    let pid = spawn(&command, &manifest, &workspace, &dir)?;
    write_status(
        &dir,
        &DeploymentStatus {
            name: name.into(),
            runtime: manifest.runtime,
            kind: manifest.kind,
            architecture: current_architecture(manifest.architecture.as_deref()),
            state: "running".into(),
            pid: Some(pid),
            command: command.to_string_lossy().into_owned(),
            workspace: workspace.to_string_lossy().into_owned(),
            version: manifest.version,
        },
    )?;
    Ok(format!("restarted {name} pid {pid}"))
}

fn remove(home: &Home, target: Option<&str>) -> Result<String, String> {
    let name = required_target(target)?;
    validate_name(name)?;
    if read_status(home, name)?.is_none() {
        return Err(format!("deployment {name} was not found"));
    }
    stop(home, Some(name))?;
    fs::remove_dir_all(instance_dir(home, name)).map_err(|err| err.to_string())?;
    Ok(format!("removed {name}"))
}

fn logs(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    let name = required_target(target)?;
    validate_name(name)?;
    if read_status(home, name)?.is_none() {
        return Err(format!("deployment {name} was not found"));
    }
    let stream = match text.unwrap_or("stdout").trim() {
        "stderr" => "stderr",
        _ => "stdout",
    };
    let path = instance_dir(home, name).join(format!("{stream}.log"));
    let mut bytes = fs::read(path).unwrap_or_default();
    if bytes.len() > MAX_LOG_BYTES {
        bytes = bytes.split_off(bytes.len() - MAX_LOG_BYTES);
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn spawn(
    command: &Path,
    manifest: &DeploymentManifest,
    workspace: &Path,
    dir: &Path,
) -> Result<u32, String> {
    let stdout = OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("stdout.log"))
        .map_err(|err| err.to_string())?;
    let stderr = OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("stderr.log"))
        .map_err(|err| err.to_string())?;
    let mut process = Command::new(command);
    process
        .args(&manifest.args)
        .current_dir(workspace)
        .envs(&manifest.env)
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr));
    process
        .spawn()
        .map(|child| child.id())
        .map_err(|err| format!("deployment could not start: {err}"))
}

fn resolve_command(home: &Home, name: &str, command: &str) -> Result<PathBuf, String> {
    if command.trim().is_empty() || Path::new(command).is_absolute() {
        return Err("manifest command must be a relative executable path".into());
    }
    let root = artifact_root(home, name)?;
    let candidate = root.join(command);
    let canonical_root =
        fs::canonicalize(&root).map_err(|err| format!("artifact root is unavailable: {err}"))?;
    let canonical = fs::canonicalize(&candidate)
        .map_err(|err| format!("runtime artifact is unavailable: {err}"))?;
    if !canonical.starts_with(&canonical_root) {
        return Err("runtime command escapes the artifact root".into());
    }
    let metadata = fs::metadata(&canonical).map_err(|err| err.to_string())?;
    if !metadata.is_file() {
        return Err("runtime command is not a file".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return Err("runtime command is not executable".into());
        }
    }
    Ok(canonical)
}

fn artifact_root(home: &Home, name: &str) -> Result<PathBuf, String> {
    validate_name(name)?;
    let root = home.root.join("deployments").join("artifacts").join(name);
    fs::create_dir_all(&root).map_err(|err| err.to_string())?;
    Ok(root)
}

fn resolve_workspace(home: &Home, name: &str, requested: Option<&str>) -> Result<PathBuf, String> {
    let root = home.root.join("deployments").join("workspaces");
    let path = crate::paths::confined_join(&root, Path::new(requested.unwrap_or(name)))?;
    fs::create_dir_all(&path).map_err(|err| err.to_string())?;
    fs::canonicalize(&path).map_err(|err| err.to_string())
}

fn refresh(mut status: DeploymentStatus) -> DeploymentStatus {
    if let Some(pid) = status.pid {
        if !pid_alive(pid) {
            status.pid = None;
            status.state = "stopped".into();
        }
    }
    status
}

fn process_command(pid: u32) -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        let raw = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
        Some(String::from_utf8_lossy(&raw).replace('\0', " "))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let output = Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "command="])
            .output()
            .ok()?;
        Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }
}

fn pid_alive(pid: u32) -> bool {
    unsafe { libc::kill(pid as i32, 0) == 0 }
}

fn required_target(target: Option<&str>) -> Result<&str, String> {
    target.ok_or_else(|| "deployment name is required".into())
}

fn validate_name(name: &str) -> Result<(), String> {
    if name.is_empty()
        || !name
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-' || ch == '_')
    {
        return Err(
            "deployment name must use lowercase letters, digits, hyphens, or underscores".into(),
        );
    }
    Ok(())
}

fn validate_runtime(runtime: &str) -> Result<(), String> {
    if runtime.trim().is_empty()
        || runtime.len() > 80
        || runtime.contains('/')
        || runtime.contains('\\')
    {
        return Err("runtime must be a short identifier".into());
    }
    Ok(())
}

fn validate_kind(kind: &str) -> Result<(), String> {
    if !matches!(kind, "agent" | "service") {
        return Err("deployment kind must be either agent or service".into());
    }
    Ok(())
}

pub(crate) fn normalize_architecture(architecture: &str) -> String {
    match architecture.trim().to_ascii_lowercase().as_str() {
        "aarch64" | "arm64" => "arm64".into(),
        "x86_64" | "amd64" => "amd64".into(),
        "armv7" | "armv7l" | "armhf" => "armv7".into(),
        "i686" | "x86" => "x86".into(),
        value => value.into(),
    }
}

fn current_architecture(requested: Option<&str>) -> Option<String> {
    requested.map(|_| normalize_architecture(std::env::consts::ARCH))
}

fn validate_architecture(requested: Option<&str>) -> Result<(), String> {
    let Some(requested) = requested else {
        return Ok(());
    };
    if requested.trim().is_empty() {
        return Err("deployment architecture cannot be empty".into());
    }
    let expected = normalize_architecture(requested);
    let actual = normalize_architecture(std::env::consts::ARCH);
    if expected != actual {
        return Err(format!(
            "deployment architecture {requested} does not match this host ({})",
            std::env::consts::ARCH
        ));
    }
    Ok(())
}

fn instances_dir(home: &Home) -> PathBuf {
    home.root.join("deployments").join("instances")
}

fn instance_dir(home: &Home, name: &str) -> PathBuf {
    instances_dir(home).join(name)
}

fn read_status(home: &Home, name: &str) -> Result<Option<DeploymentStatus>, String> {
    let path = instance_dir(home, name).join("status.json");
    if !path.exists() {
        return Ok(None);
    }
    read_json(&path).map(Some)
}

fn write_status(dir: &Path, status: &DeploymentStatus) -> Result<(), String> {
    write_json(&dir.join("status.json"), status)
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    let mut file = File::create(path).map_err(|err| err.to_string())?;
    let bytes = serde_json::to_vec_pretty(value).map_err(|err| err.to_string())?;
    file.write_all(&bytes).map_err(|err| err.to_string())
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T, String> {
    let mut text = String::new();
    File::open(path)
        .map_err(|err| err.to_string())?
        .read_to_string(&mut text)
        .map_err(|err| err.to_string())?;
    serde_json::from_str(&text).map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn rejects_absolute_commands() {
        let dir = tempfile::tempdir().unwrap();
        let home = Home::new(dir.path());
        let manifest = serde_json::json!({"name":"demo","runtime":"test","command":"/bin/sh"});
        let error = execute(
            &home,
            "agent.deploy",
            Some("demo"),
            Some(&manifest.to_string()),
        )
        .unwrap_err();
        assert!(error.contains("relative executable"));
    }

    #[test]
    fn duplicate_handoff_keeps_the_saved_manifest() {
        let dir = tempfile::tempdir().unwrap();
        let home = Home::new(dir.path());
        let artifact = artifact_root(&home, "worker").unwrap().join("program");
        fs::write(&artifact, b"#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(&artifact, fs::Permissions::from_mode(0o755)).unwrap();
        let mut request = serde_json::json!({
            "name":"worker", "runtime":"example", "command":"program", "start":false
        });
        deploy(&home, Some("worker"), Some(&request.to_string())).unwrap();
        let record = instance_dir(&home, "worker");
        let manifest = record.join("manifest.json");
        let original = fs::read(&manifest).unwrap();
        let mut active = read_status(&home, "worker").unwrap().unwrap();
        active.pid = Some(std::process::id());
        active.state = "running".into();
        write_status(&record, &active).unwrap();
        request["args"] = serde_json::json!(["changed"]);
        let error = deploy(&home, Some("worker"), Some(&request.to_string())).unwrap_err();
        assert!(error.contains("already running"));
        assert_eq!(fs::read(manifest).unwrap(), original);
    }

    #[test]
    fn workspace_is_validated_before_creation() {
        let dir = tempfile::tempdir().unwrap();
        let home = Home::new(dir.path());
        assert!(resolve_workspace(&home, "worker", Some("../outside")).is_err());
        assert!(!dir.path().join("deployments/outside").exists());
        let path = resolve_workspace(&home, "worker", Some("jobs/current")).unwrap();
        assert!(path.is_dir() && path.ends_with("deployments/workspaces/jobs/current"));
    }

    #[test]
    fn deploys_and_reads_a_staged_runtime() {
        let dir = tempfile::tempdir().unwrap();
        let home = Home::new(dir.path());
        let artifact = dir.path().join("deployments/artifacts/demo/runtime");
        fs::create_dir_all(artifact.parent().unwrap()).unwrap();
        fs::write(&artifact, b"#!/bin/sh\necho ready\nsleep 2\n").unwrap();
        fs::set_permissions(&artifact, fs::Permissions::from_mode(0o755)).unwrap();
        let manifest = serde_json::json!({"name":"demo","kind":"service","runtime":"test","architecture":std::env::consts::ARCH,"command":"runtime"});
        let result = execute(
            &home,
            "agent.deploy",
            Some("demo"),
            Some(&manifest.to_string()),
        )
        .unwrap();
        assert!(result.starts_with("deployed demo pid"));
        let listed = execute(&home, "agent.list", None, None).unwrap();
        assert!(listed.contains("\"name\": \"demo\""));
        let _ = execute(&home, "agent.stop", Some("demo"), None);
    }

    #[test]
    fn rejects_unknown_kinds_and_other_architectures() {
        let dir = tempfile::tempdir().unwrap();
        let home = Home::new(dir.path());
        let unknown_kind = serde_json::json!({
            "name":"demo","kind":"saas","runtime":"test","command":"runtime"
        });
        let error = execute(
            &home,
            "agent.deploy",
            Some("demo"),
            Some(&unknown_kind.to_string()),
        )
        .unwrap_err();
        assert!(error.contains("kind must be either agent or service"));

        let wrong_arch = serde_json::json!({
            "name":"demo","runtime":"test","architecture":"definitely-not-this-host","command":"runtime"
        });
        let error = execute(
            &home,
            "agent.deploy",
            Some("demo"),
            Some(&wrong_arch.to_string()),
        )
        .unwrap_err();
        assert!(error.contains("does not match this host"));
    }
}
