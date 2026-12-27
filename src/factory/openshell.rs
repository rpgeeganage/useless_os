//! Small adapter over the installed OpenShell client. All commands, paths,
//! resource limits and policy are supplied by the device, never by an RPC.
use super::{error, openshell, MAX_TEXT};
use serde_json::Value;
use std::io::{Seek, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub(super) const POLICY: &str = include_str!("policy.yaml");
pub(super) const ROOT: &str = "/workspace";
const OUTPUT: usize = 32 * 1024;

pub(super) struct Gateway<'a>(pub &'a str);

impl Gateway<'_> {
    fn command(&self) -> Result<Command, String> {
        let mut cmd = Command::new(openshell().ok_or("openshell_cli_missing")?);
        cmd.env_clear().env("PATH", "/usr/bin:/bin");
        for key in ["HOME", "XDG_CONFIG_HOME", "XDG_STATE_HOME"] {
            if let Some(value) = std::env::var_os(key) {
                cmd.env(key, value);
            }
        }
        cmd.args(["--gateway", self.0, "--color", "never"]);
        Ok(cmd)
    }

    fn invoke(&self, args: &[&str], limit: u64, cap: usize) -> Result<String, String> {
        let mut cmd = self.command()?;
        cmd.args(args);
        crate::process::run_with_input(cmd, Duration::from_secs(limit), cap, Stdio::null())
    }
}
impl super::managed::Engine for Gateway<'_> {
    fn check(&self) -> Result<(), String> {
        let raw = self
            .invoke(&["status", "-o", "json"], 10, MAX_TEXT)
            .map_err(|_| "gateway_unavailable")?;
        let result: Value = serde_json::from_str(&raw).map_err(|_| "invalid_gateway_response")?;
        if result["status"] != "connected"
            || result["gateway"] != self.0
            || result["authentication"]["status"] != "authenticated"
            || !result["server"]
                .as_str()
                .is_some_and(|s| s.starts_with("https://"))
        {
            return Err("authenticated_https_gateway_required".into());
        }
        Ok(())
    }

    // Return None only on an explicit not-found response. A transport
    // failure never authorizes dropping the device's ownership record.
    fn get(&self, name: &str) -> Result<Option<Value>, String> {
        match self.invoke(&["sandbox", "get", name, "-o", "json"], 10, 256 * 1024) {
            Ok(raw) => {
                let info: Value =
                    serde_json::from_str(&raw).map_err(|_| "invalid_sandbox_response")?;
                if info["name"] != name
                    || !info["id"].as_str().is_some_and(crate::caller::safe_id)
                    || !info["phase"].is_string()
                {
                    return Err("invalid_sandbox_identity".into());
                }
                Ok(Some(info))
            }
            Err(m) if m.contains("sandbox not found") => Ok(None),
            Err(_) => Err("sandbox_lookup_failed".into()),
        }
    }

    fn create(&self, name: &str, image: &str, _ttl: u64) -> Result<Value, String> {
        let mut file = tempfile::Builder::new()
            .suffix(".yaml")
            .tempfile()
            .map_err(error)?;
        file.write_all(POLICY.as_bytes()).map_err(error)?;
        self.invoke(
            &[
                "sandbox",
                "create",
                "--name",
                name,
                "--from",
                image,
                "--policy",
                file.path().to_str().ok_or("invalid_policy_path")?,
                "--no-auto-providers",
                "--no-tty",
                "--detach",
                "--no-create-retry",
                "--cpu",
                "1",
                "--memory",
                "512Mi",
                "--timeout",
                "90",
                "--",
                "/bin/sleep",
                "3600",
            ],
            105,
            OUTPUT,
        )
        .map_err(|_| "provisioning_failed")?;
        let start = Instant::now();
        loop {
            if let Some(info) = self.get(name)? {
                if matches!(
                    info["phase"].as_str(),
                    Some("Ready" | "Error" | "Failed" | "Terminated")
                ) {
                    return Ok(info);
                }
            }
            if start.elapsed() > Duration::from_secs(90) {
                return Err("provisioning_timeout".into());
            }
            std::thread::sleep(Duration::from_millis(450));
        }
    }

    fn remove(&self, name: &str) -> Result<bool, String> {
        self.invoke(&["sandbox", "delete", name], 25, MAX_TEXT)
            .map_err(|_| "sandbox_delete_failed")?;
        for _ in 0..12 {
            if self.get(name)?.is_none() {
                return Ok(true);
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        Ok(false)
    }

    fn upload(&self, name: &str, source: &Path, destination: &str) -> Result<(), String> {
        self.invoke(
            &[
                "sandbox",
                "upload",
                "--no-git-ignore",
                name,
                source.to_str().ok_or("invalid_source_path")?,
                destination,
            ],
            60,
            MAX_TEXT,
        )
        .map(|_| ())
        .map_err(|_| "source_upload_failed".into())
    }

    fn exec(
        &self,
        name: &str,
        cwd: &str,
        argv: &[&str],
        task: Option<&str>,
    ) -> Result<String, String> {
        let mut cmd = self.command()?;
        let timeout = if task.is_some() { 30 } else { 90 };
        cmd.args([
            "sandbox",
            "exec",
            "--no-tty",
            "--no-login-shell",
            "-n",
            name,
            "--workdir",
            cwd,
            "--timeout",
            &timeout.to_string(),
            "--",
        ])
        .args(argv);
        let stdin = if let Some(text) = task {
            let mut input = tempfile::tempfile().map_err(error)?;
            input.write_all(text.as_bytes()).map_err(error)?;
            input.rewind().map_err(error)?;
            input.into()
        } else {
            Stdio::null()
        };
        let run = if task.is_some() {
            crate::process::worker_output
        } else {
            crate::process::run_with_input
        };
        run(cmd, Duration::from_secs(timeout + 5), OUTPUT, stdin)
    }
}
