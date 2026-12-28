//! Optional local Linux container engine. Only device configuration selects
//! the daemon and preloaded image. No client-supplied CLI flags or host mounts.
use super::{
    error, executable,
    managed::{Backend, Engine},
    openshell::ROOT,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs::File,
    io::{Seek, Write},
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

const MEMORY: u64 = 512 * 1024 * 1024;
const OUTPUT: usize = 32 * 1024;
const WORK: &str = "/workspace:rw,exec,nosuid,nodev,size=128m,uid=1000,gid=1000,mode=0700";
const TEMP: &str = "/tmp:rw,noexec,nosuid,nodev,size=64m,mode=1777";
const PIDS: i64 = 96;
pub(super) const PROFILE: &[&str] = &[
    "--detach",
    "--rm",
    "--pull=never",
    "--network=none",
    "--read-only",
    "--user=1000:1000",
    "--cap-drop=ALL",
    "--security-opt=no-new-privileges:true",
    "--pids-limit=96",
    "--cpus=1",
    "--memory=512m",
    "--memory-swap=512m",
    "--no-healthcheck",
    "--log-driver=none",
    "--tmpfs",
    WORK,
    "--tmpfs",
    TEMP,
    "--workdir",
    ROOT,
    "--entrypoint=/bin/sleep",
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Resources {
    #[serde(default = "default_cpus")]
    pub cpus: u8,
    #[serde(default = "default_memory")]
    pub memory_mib: u32,
    #[serde(default = "default_workspace")]
    pub workspace_mib: u32,
}

fn default_cpus() -> u8 {
    1
}
fn default_memory() -> u32 {
    512
}
fn default_workspace() -> u32 {
    128
}

impl Default for Resources {
    fn default() -> Self {
        Self {
            cpus: 1,
            memory_mib: 512,
            workspace_mib: 128,
        }
    }
}

impl Resources {
    pub(super) fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        if !(1..=4).contains(&self.cpus)
            || !(256..=4096).contains(&self.memory_mib)
            || !(64..=1024).contains(&self.workspace_mib)
            || self.workspace_mib >= self.memory_mib
        {
            return Err("invalid_runtime_config".into());
        }
        Ok(())
    }

    fn memory_bytes(&self) -> u64 {
        if self.memory_mib == 512 {
            MEMORY
        } else {
            u64::from(self.memory_mib) * 1024 * 1024
        }
    }

    fn nano_cpus(&self) -> u64 {
        u64::from(self.cpus) * 1_000_000_000
    }

    fn work(&self) -> String {
        format!(
            "/workspace:rw,exec,nosuid,nodev,size={}m,uid=1000,gid=1000,mode=0700",
            self.workspace_mib
        )
    }

    pub(super) fn flags(&self) -> Vec<String> {
        vec![
            "--detach".into(),
            "--rm".into(),
            "--pull=never".into(),
            "--network=none".into(),
            "--read-only".into(),
            "--user=1000:1000".into(),
            "--cap-drop=ALL".into(),
            "--security-opt=no-new-privileges:true".into(),
            format!("--pids-limit={PIDS}"),
            format!("--cpus={}", self.cpus),
            format!("--memory={}m", self.memory_mib),
            format!("--memory-swap={}m", self.memory_mib),
            "--no-healthcheck".into(),
            "--log-driver=none".into(),
            "--tmpfs".into(),
            self.work(),
            "--tmpfs".into(),
            TEMP.into(),
            "--workdir".into(),
            ROOT.into(),
            "--entrypoint=/bin/sleep".into(),
        ]
    }
}

pub(super) struct Docker<'a> {
    pub backend: Backend,
    pub socket: &'a str,
    pub id: Option<&'a str>,
    pub resources: Resources,
}

fn valid_id(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

pub(super) fn verify(info: &Value) -> Result<(), String> {
    verify_profile(info, &Resources::default())
}

pub(super) fn verify_profile(info: &Value, resources: &Resources) -> Result<(), String> {
    resources.validate().map_err(|_| "sandbox_policy_changed")?;
    let h = &info["host"];
    let work = resources.work();
    if info["user"] != "1000:1000"
        || h["Privileged"] != false
        || h["NetworkMode"] != "none"
        || h["ReadonlyRootfs"] != true
        || h["PidsLimit"] != PIDS
        || h["Memory"] != resources.memory_bytes()
        || h["MemorySwap"] != resources.memory_bytes()
        || h["NanoCpus"] != resources.nano_cpus()
        || h["CapDrop"] != json!(["ALL"]) && h["CapDrop"] != json!(["CAP_ALL"])
        || !h["SecurityOpt"].as_array().is_some_and(|opts| {
            opts.iter()
                .any(|v| v == "no-new-privileges:true" || v == "no-new-privileges")
        })
        || h["Tmpfs"][ROOT] != work.split_once(':').unwrap().1
        || h["Tmpfs"]["/tmp"] != TEMP.split_once(':').unwrap().1
        || h["Tmpfs"].as_object().map(|v| v.len()) != Some(2)
        || ["Binds", "Devices", "CapAdd", "VolumesFrom", "Mounts"]
            .iter()
            .any(|key| !h[key].is_null() && h[key] != json!([]))
        || !info["mounts"]
            .as_array()
            .is_some_and(|m| m.iter().all(|x| x["Type"] == "tmpfs"))
    {
        return Err("sandbox_policy_changed".into());
    }
    Ok(())
}

impl Docker<'_> {
    // Only the verified immutable engine container ID can be sampled.
    // Never report host-wide counters or substitute zero for missing cgroups.
    pub(super) fn resources(&self, name: &str) -> Option<Value> {
        let id = self.id.filter(|id| valid_id(id))?;
        let info = self.get(name).ok()??;
        if info["host"]["CgroupnsMode"] != "private"
            || info["phase"] != "Ready"
            || verify_profile(&info, &self.resources).is_err()
        {
            return None;
        }
        let sample = self
            .invoke(
                &[
                    "exec",
                    id,
                    "/bin/cat",
                    "/sys/fs/cgroup/cpu.stat",
                    "/sys/fs/cgroup/memory.peak",
                ],
                3,
            )
            .ok()?;
        let cpu = sample
            .lines()
            .find_map(|l| l.strip_prefix("usage_usec "))?
            .parse::<u64>()
            .ok()?;
        let peak = sample.lines().last()?.parse::<u64>().ok()?;
        Some(json!({"cpu_usec":cpu,"memory_peak_bytes":peak}))
    }

    pub(super) fn image_id(&self, image: &str) -> Result<String, String> {
        // Resolve once. Do not pull, honor a mutable tag after inspection,
        // or let image VOLUME instructions create writable storage.
        let raw = self
            .invoke(
                &[
                    "image",
                    "inspect",
                    "--format",
                    r#"{"id":{{json .Id}},"volumes":{{json .Config.Volumes}}}"#,
                    image,
                ],
                10,
            )
            .map_err(|err| {
                if err.contains("No such image") || err.contains("No such object") {
                    "local_image_required"
                } else {
                    "image_lookup_failed"
                }
            })?;
        let meta: Value = serde_json::from_str(&raw).map_err(|_| "invalid_image_metadata")?;
        let id = meta["id"]
            .as_str()
            .filter(|s| s.strip_prefix("sha256:").is_some_and(valid_id))
            .ok_or("invalid_image_identity")?;
        if !meta["volumes"].is_null() && meta["volumes"] != json!({}) {
            return Err("image_volumes_denied".into());
        }
        Ok(id.to_owned())
    }
    fn cmd(&self) -> Result<(Command, tempfile::TempDir), String> {
        // Avoid inheriting the service user's Docker credentials, proxy
        // variables and contexts through the CLI's default configuration.
        let config = tempfile::tempdir().map_err(error)?;
        let mut cmd = Command::new(executable("docker").ok_or("docker_cli_missing")?);
        cmd.env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("DOCKER_CONFIG", config.path())
            .arg("--host")
            .arg(format!("unix://{}", self.socket));
        Ok((cmd, config))
    }
    fn invoke(&self, args: &[&str], timeout: u64) -> Result<String, String> {
        let (mut cmd, _config) = self.cmd()?;
        cmd.args(args);
        crate::process::worker_output(cmd, Duration::from_secs(timeout), 128 * 1024, Stdio::null())
    }
    fn run(&self, cwd: &str, args: &[&str], stdin: Stdio, task: bool) -> Result<String, String> {
        let id = self
            .id
            .filter(|s| valid_id(s))
            .ok_or("invalid_sandbox_identity")?;
        let (mut cmd, _config) = self.cmd()?;
        cmd.args(["exec", "--interactive", "--workdir", cwd, id])
            .args(args);
        if task {
            crate::process::worker_output(cmd, Duration::from_secs(30), OUTPUT, stdin)
        } else {
            crate::process::run_with_input(cmd, Duration::from_secs(90), OUTPUT, stdin)
        }
    }
}

// The operator must register a real Kata shim with the trusted engine.
// Never accept a runtime alias pointing at the default OCI runtime.
pub(super) fn parse_rootless_info(info: &Value, expected_daemon: &str) -> Result<(), String> {
    let options = info["SecurityOptions"]
        .as_array()
        .ok_or("rootless_evidence_missing")?;
    let markers: Vec<_> = options
        .iter()
        .filter_map(|value| value.as_str())
        .filter(|value| *value == "name=rootless")
        .collect();
    if markers.len() != 1 {
        return Err("rootless_evidence_missing".into());
    }
    if info["MemoryLimit"] != true || info["PidsLimit"] != true || info["CPUCfs"] != true {
        return Err("rootless_limits_unavailable".into());
    }
    let daemon = info["ID"].as_str().unwrap_or("");
    if expected_daemon.is_empty() || daemon.is_empty() || daemon != expected_daemon {
        return Err("daemon_identity_changed".into());
    }
    Ok(())
}

pub(super) fn require_rootless(socket: &str, expected_daemon: &str) -> Result<(), String> {
    if socket == "/var/run/docker.sock" || socket.is_empty() {
        return Err("rootless_socket_required".into());
    }
    let docker = Docker {
        backend: Backend::Docker,
        socket,
        id: None,
        resources: Resources::default(),
    };
    let raw = docker
        .invoke(&["info", "--format", "{{json .}}"], 10)
        .map_err(|_| "docker_unavailable")?;
    let info: Value = serde_json::from_str(&raw).map_err(|_| "rootless_evidence_missing")?;
    parse_rootless_info(&info, expected_daemon)
}

fn kata_registered(cfg: &Value) -> bool {
    cfg["runtimeType"] == "io.containerd.kata.v2"
        || cfg["path"].as_str().is_some_and(|p| {
            matches!(
                Path::new(p).file_name().and_then(|v| v.to_str()),
                Some("containerd-shim-kata-v2" | "kata-runtime" | "io.containerd.kata.v2")
            )
        })
}

fn runsc_registered(cfg: &Value) -> bool {
    cfg["path"]
        .as_str()
        .is_some_and(|p| Path::new(p).file_name().and_then(|v| v.to_str()) == Some("runsc"))
}

pub(super) fn check_registration(backend: Backend, raw: &str) -> Result<(), String> {
    let cfg = serde_json::from_str::<Value>(raw).ok();
    let (ok, missing) = match backend {
        Backend::Kata => (
            cfg.as_ref().is_some_and(kata_registered),
            "kata_runtime_unavailable",
        ),
        Backend::Gvisor => (
            cfg.as_ref().is_some_and(runsc_registered),
            "gvisor_runtime_unavailable",
        ),
        _ => return Ok(()),
    };
    if ok {
        Ok(())
    } else {
        Err(missing.into())
    }
}

impl Engine for Docker<'_> {
    fn capture(&self, cwd: &str, path: &str) -> Result<Vec<u8>, String> {
        let id = self
            .id
            .filter(|s| valid_id(s))
            .ok_or("invalid_sandbox_identity")?;
        let (mut cmd, _config) = self.cmd()?;
        let code="import pathlib,sys; p=pathlib.Path(sys.argv[1]); assert p.is_file() and not p.is_symlink() and p.stat().st_size<=8388608; print(p.read_bytes().hex())";
        cmd.args([
            "exec",
            "--workdir",
            cwd,
            id,
            "python3",
            "-I",
            "-S",
            "-c",
            code,
            path,
        ]);
        let out = crate::process::worker_output(
            cmd,
            Duration::from_secs(30),
            16 * 1024 * 1024 + 4,
            Stdio::null(),
        )?;
        hex::decode(out.trim()).map_err(error)
    }
    fn check(&self) -> Result<(), String> {
        if self
            .invoke(&["version", "--format", "{{.Server.Os}}"], 10)
            .map_err(|_| "docker_unavailable")?
            .trim()
            != "linux"
        {
            return Err("linux_containers_required".into());
        }
        if matches!(self.backend, Backend::Kata | Backend::Gvisor) {
            let (format, missing) = if self.backend == Backend::Kata {
                (
                    r#"{{json (index .Runtimes "kata")}}"#,
                    "kata_runtime_unavailable",
                )
            } else {
                (
                    r#"{{json (index .Runtimes "runsc")}}"#,
                    "gvisor_runtime_unavailable",
                )
            };
            let raw = self
                .invoke(&["info", "--format", format], 10)
                .map_err(|_| missing)?;
            check_registration(self.backend, &raw)?;
        }
        Ok(())
    }
    fn create(&self, name: &str, image: &str, ttl: u64) -> Result<Value, String> {
        let id = self.image_id(image)?;
        let tag = format!("useless.os.sandbox={name}");
        let mut args = vec!["run", "--name", name, "--label", &tag];
        if self.backend == Backend::Kata {
            args.push("--runtime=kata");
        } else if self.backend == Backend::Gvisor {
            args.push("--runtime=runsc");
        }
        let flags = self.resources.flags();
        args.extend(flags.iter().map(String::as_str));
        let lifetime = ttl.to_string();
        args.extend([id.as_str(), lifetime.as_str()]);
        let created = self.invoke(&args, 60).map_err(|_| "provisioning_failed")?;
        let info = self.get(name)?.ok_or("sandbox_missing")?;
        if info["id"] != created.trim() {
            return Err("sandbox_identity_changed".into());
        }
        Ok(info)
    }
    fn get(&self, name: &str) -> Result<Option<Value>, String> {
        let format = r#"{"id":{{json .Id}},"name":{{json .Name}},"owner":{{json (index .Config.Labels "useless.os.sandbox")}},"running":{{json .State.Running}},"host":{{json .HostConfig}},"user":{{json .Config.User}},"mounts":{{json .Mounts}}}"#;
        let raw = match self.invoke(&["container", "inspect", "--format", format, name], 10) {
            Ok(s) => s,
            Err(e) if e.contains("No such container:") || e.contains("No such object:") => {
                return Ok(None)
            }
            Err(_) => return Err("sandbox_lookup_failed".into()),
        };
        let mut info: Value = serde_json::from_str(&raw).map_err(|_| "invalid_sandbox_response")?;
        if info["name"] != format!("/{name}")
            || info["owner"] != name
            || !info["id"].as_str().is_some_and(valid_id)
            || self.id.is_some_and(|id| info["id"] != id)
        {
            return Err("sandbox_identity_changed".into());
        }
        info["phase"] = json!(if info["running"] == true {
            "Ready"
        } else {
            "Stopped"
        });
        Ok(Some(info))
    }
    fn remove(&self, name: &str) -> Result<bool, String> {
        if let Some(info) = self.get(name)? {
            let id = info["id"].as_str().ok_or("invalid_sandbox_identity")?;
            self.invoke(&["container", "rm", "--force", id], 25)
                .map_err(|_| "sandbox_delete_failed")?;
        }
        Ok(self.get(name)?.is_none())
    }
    fn upload(&self, _name: &str, source: &Path, destination: &str) -> Result<(), String> {
        let file = File::open(source).map_err(error)?;
        self.run(
            ROOT,
            &["dd", &format!("of={destination}"), "status=none"],
            file.into(),
            false,
        )
        .map(|_| ())
        .map_err(|_| "source_upload_failed".into())
    }
    fn exec(
        &self,
        _name: &str,
        cwd: &str,
        argv: &[&str],
        task: Option<&str>,
    ) -> Result<String, String> {
        let input = if let Some(data) = task {
            let mut f = tempfile::tempfile().map_err(error)?;
            f.write_all(data.as_bytes()).map_err(error)?;
            f.rewind().map_err(error)?;
            f.into()
        } else {
            Stdio::null()
        };
        self.run(cwd, argv, input, task.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_default_runtime_aliases_for_gvisor() {
        assert!(runsc_registered(&json!({"path":"/usr/bin/runsc"})));
        assert!(!runsc_registered(&json!({"path":"/usr/bin/runc"})));
        assert!(!runsc_registered(
            &json!({"runtimeType":"io.containerd.runc.v2"})
        ));
    }
    #[test]
    fn kata_does_not_accept_an_oci_fallback() {
        assert!(kata_registered(
            &json!({"runtimeType":"io.containerd.kata.v2"})
        ));
        assert!(kata_registered(
            &json!({"path":"/opt/kata/bin/containerd-shim-kata-v2"})
        ));
        assert!(!kata_registered(&json!({"path":"/usr/bin/runc"})));
        assert!(!kata_registered(&json!(null)));
    }

    #[test]
    fn uos_h06_rootless_fixture_requires_marker_and_limits() {
        let complete = json!({
            "ID": "daemon-aaa",
            "SecurityOptions": ["name=seccomp,profile=builtin", "name=rootless"],
            "MemoryLimit": true,
            "PidsLimit": true,
            "CPUCfs": true
        });
        assert!(parse_rootless_info(&complete, "daemon-aaa").is_ok());
        let mut missing = complete.clone();
        missing["SecurityOptions"] = json!(["name=seccomp,profile=builtin"]);
        assert_eq!(
            parse_rootless_info(&missing, "daemon-aaa").unwrap_err(),
            "rootless_evidence_missing"
        );
        let mut misleading = complete.clone();
        misleading["SecurityOptions"] = json!(["name=seccomp,profile=builtin", "name=rootlesskit"]);
        assert_eq!(
            parse_rootless_info(&misleading, "daemon-aaa").unwrap_err(),
            "rootless_evidence_missing"
        );
        let mut limits = complete.clone();
        limits["MemoryLimit"] = json!(false);
        assert_eq!(
            parse_rootless_info(&limits, "daemon-aaa").unwrap_err(),
            "rootless_limits_unavailable"
        );
        let mut ambiguous = complete.clone();
        ambiguous["SecurityOptions"] = json!(["name=rootless", "name=rootless"]);
        assert_eq!(
            parse_rootless_info(&ambiguous, "daemon-aaa").unwrap_err(),
            "rootless_evidence_missing"
        );
        assert_eq!(
            parse_rootless_info(&complete, "daemon-bbb").unwrap_err(),
            "daemon_identity_changed"
        );
        assert_eq!(
            require_rootless("/var/run/docker.sock", "daemon-aaa").unwrap_err(),
            "rootless_socket_required"
        );
        assert!(verify(&json!({
            "user": "1000:1000", "mounts": [],
            "host": {
                "Privileged": false, "NetworkMode":"none", "ReadonlyRootfs":true,
                "PidsLimit":96,"Memory": MEMORY,"MemorySwap": MEMORY,"NanoCpus":1_000_000_000,
                "CapDrop":["ALL"], "SecurityOpt":["no-new-privileges:true"],
                "Tmpfs":{"/workspace":WORK.split_once(':').unwrap().1,"/tmp":TEMP.split_once(':').unwrap().1}
            }
        })).is_ok());
    }

    #[test]
    fn refuse_weakened_container_profiles() {
        let expected = json!({
            "user": "1000:1000", "mounts": [],
            "host": {
                "Privileged": false, "NetworkMode":"none", "ReadonlyRootfs":true,
                "PidsLimit":96,"Memory": MEMORY,"MemorySwap": MEMORY,"NanoCpus":1_000_000_000,
                "CapDrop":["ALL"], "SecurityOpt":["no-new-privileges:true"],
                "Tmpfs":{"/workspace":WORK.split_once(':').unwrap().1,"/tmp":TEMP.split_once(':').unwrap().1}
            }
        });
        assert!(verify(&expected).is_ok());
        for (path, value) in [
            ("/host/Privileged", json!(true)),
            ("/user", json!("root")),
            ("/host/NetworkMode", json!("bridge")),
            ("/host/ReadonlyRootfs", json!(false)),
            ("/host/CapDrop", json!([])),
            ("/host/SecurityOpt", json!([])),
            ("/host/Tmpfs", json!({})),
            ("/host/PidsLimit", json!(0)),
            ("/mounts", json!([{"Type":"bind"}])),
        ] {
            let mut info = expected.clone();
            *info.pointer_mut(path).unwrap() = value;
            assert!(verify(&info).is_err(), "{path}");
        }
    }

    fn inspect(resources: &Resources) -> Value {
        json!({
            "user": "1000:1000", "mounts": [],
            "host": {
                "Privileged": false, "NetworkMode":"none", "ReadonlyRootfs":true,
                "PidsLimit": PIDS,
                "Memory": resources.memory_bytes(),
                "MemorySwap": resources.memory_bytes(),
                "NanoCpus": resources.nano_cpus(),
                "CapDrop":["ALL"], "SecurityOpt":["no-new-privileges:true"],
                "Tmpfs":{
                    "/workspace": resources.work().split_once(':').unwrap().1,
                    "/tmp": TEMP.split_once(':').unwrap().1
                }
            }
        })
    }

    #[test]
    fn uos_v05_default_profile_matches_original_flags_and_limits() {
        let resources = Resources::default();
        assert_eq!(
            resources.flags(),
            PROFILE
                .iter()
                .map(|flag| (*flag).to_string())
                .collect::<Vec<_>>()
        );
        assert!(verify(&inspect(&resources)).is_ok());
        assert!(verify_profile(&inspect(&resources), &resources).is_ok());
        assert_eq!(MEMORY, 512 * 1024 * 1024);
    }

    #[test]
    fn uos_v05_larger_lower_and_mismatched_profiles_fail_closed() {
        let larger = Resources {
            cpus: 2,
            memory_mib: 1024,
            workspace_mib: 256,
        };
        let lower = Resources {
            cpus: 1,
            memory_mib: 256,
            workspace_mib: 64,
        };
        assert!(larger.validate().is_ok());
        assert!(lower.validate().is_ok());
        assert_ne!(larger.flags(), Resources::default().flags());
        assert!(verify_profile(&inspect(&larger), &larger).is_ok());
        assert!(verify_profile(&inspect(&lower), &lower).is_ok());
        assert!(verify_profile(&inspect(&Resources::default()), &larger).is_err());

        let mut cpu = inspect(&larger);
        cpu["host"]["NanoCpus"] = json!(1_000_000_000);
        assert!(verify_profile(&cpu, &larger).is_err());
        let mut memory = inspect(&larger);
        memory["host"]["Memory"] = json!(MEMORY);
        assert!(verify_profile(&memory, &larger).is_err());
        let mut swap = inspect(&larger);
        swap["host"]["MemorySwap"] = json!(MEMORY);
        assert!(verify_profile(&swap, &larger).is_err());
        let mut pids = inspect(&larger);
        pids["host"]["PidsLimit"] = json!(0);
        assert!(verify_profile(&pids, &larger).is_err());
        let mut tmpfs = inspect(&larger);
        tmpfs["host"]["Tmpfs"]["/workspace"] =
            json!("rw,exec,nosuid,nodev,size=128m,uid=1000,gid=1000,mode=0700");
        assert!(verify_profile(&tmpfs, &larger).is_err());
        let mut mounts = inspect(&larger);
        mounts["mounts"] = json!([{"Type":"bind"}]);
        assert!(verify_profile(&mounts, &larger).is_err());

        assert!(Resources {
            cpus: 8,
            memory_mib: 1024,
            workspace_mib: 256,
        }
        .validate()
        .is_err());
        assert!(
            serde_json::from_str::<Resources>(r#"{"cpus":2,"flags":["--privileged"]}"#).is_err()
        );
    }
}
