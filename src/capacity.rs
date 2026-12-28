use crate::state::Home;
use serde::{Deserialize, Serialize};
use std::{fs, io::Read, path::Path};
#[cfg(any(target_os = "linux", test))]
mod cgroups;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Flags {
    #[serde(default)]
    disabled: Vec<String>,
    max_parallel_jobs: Option<usize>,
}

fn flags(home: &Home) -> Result<Flags, String> {
    let path = Path::new("features.json");
    let file = crate::paths::confined_join(&home.root, path)?;
    if !file.try_exists().map_err(|e| e.to_string())? {
        return Ok(Flags::default());
    }
    if !file.is_file() {
        return Err("invalid_features".into());
    }
    let mut bytes = vec![];
    crate::paths::open_read(&home.root, path)?
        .take(8193)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    let flags: Flags = serde_json::from_slice(&bytes).map_err(|_| "invalid_features")?;
    if bytes.len() > 8192
        || flags
            .max_parallel_jobs
            .is_some_and(|n| !(1..=4).contains(&n))
        || flags.disabled.iter().any(|name| {
            !FEATURE_CATALOG
                .iter()
                .any(|(id, rank)| id == name && *rank != "essential")
        })
    {
        return Err("invalid_features".into());
    }
    Ok(flags)
}

const GIB_KB: u64 = 1024 * 1024;
const DISK_FREE_MIN: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Rank {
    Essential,
    Good,
    Nice,
    Scaled,
    Optional,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tier {
    Survival,
    Compact,
    Full,
    Large,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Limit {
    pub feature: String,
    pub rank: Rank,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Capacity {
    pub ram_kb: u64,
    pub cpu_count: usize,
    pub disk_free_bytes: u64,
    pub tier: Tier,
    pub limited: Vec<Limit>,
    pub notice: String,
    pub disabled: Vec<String>,
    pub configuration_valid: bool,
    pub parallel_jobs: usize,
    pub queue_capacity: usize,
    pub container_limited: bool,
    pub runtime: Option<String>,
}

pub fn stub_path(home: &Home) -> std::path::PathBuf {
    home.root.join("capacity.stub")
}

pub fn snapshot_path(home: &Home) -> std::path::PathBuf {
    home.mind_dir().join("capacity.json")
}

pub fn measure(home: &Home) -> Capacity {
    if let Ok(raw) = fs::read_to_string(stub_path(home)) {
        return from_stub(home, &raw);
    }
    #[allow(unused_mut)]
    let mut ram = crate::observe::memory_kb().0.unwrap_or(0);
    #[allow(unused_mut)]
    let mut cpus = crate::observe::cpu_count().unwrap_or(1);
    let host = (ram, cpus);
    #[cfg(target_os = "linux")]
    cgroups::clamp(
        Path::new("/sys/fs/cgroup"),
        &fs::read_to_string("/proc/self/cgroup").unwrap_or_default(),
        &mut ram,
        &mut cpus,
    );
    // statvfs only. Never walk a caller workspace on the admission path.
    let disk = crate::observe::filesystem_bytes(&home.root)
        .map(|v| v.1)
        .unwrap_or(0);
    let mut result = build(home, ram, cpus, disk);
    result.container_limited = host != (ram, cpus);
    result
}

pub fn remember(home: &Home) -> Capacity {
    let capacity = measure(home);
    let _ = home.ensure_layout();
    let _ = fs::write(
        snapshot_path(home),
        serde_json::to_vec_pretty(&capacity).unwrap_or_default(),
    );
    capacity
}

pub fn current(home: &Home) -> Capacity {
    // The saved snapshot is evidence, never an authorization cache.
    measure(home)
}

pub fn read(home: &Home) -> Result<String, String> {
    serde_json::to_string(&remember(home)).map_err(|err| err.to_string())
}

pub fn allows(home: &Home, action: &str) -> Result<(), String> {
    current(home).allows(action)
}

impl Capacity {
    pub fn active(&self, name: &str) -> bool {
        FEATURE_CATALOG.iter().any(|(id, _)| *id == name)
            && !self.limited.iter().any(|l| l.feature == name)
    }
    pub fn allows(&self, action: &str) -> Result<(), String> {
        if let Some(limit) = self
            .limited
            .iter()
            .find(|l| feature_actions(&l.feature).contains(&action))
        {
            return Err(format!(
                "limited on this machine: {}. {}",
                limit.feature, limit.reason
            ));
        }
        Ok(())
    }
}

pub fn notice(home: &Home) -> String {
    current(home).notice
}

pub fn board(home: &Home) -> serde_json::Value {
    let capacity = current(home);
    let limited: std::collections::BTreeMap<_, _> = capacity
        .limited
        .iter()
        .map(|limit| (limit.feature.as_str(), limit))
        .collect();
    let mut features = Vec::new();
    for (name, rank) in FEATURE_CATALOG {
        let limit = limited.get(name);
        features.push(serde_json::json!({
            "name": name,
            "rank": rank,
            "active": limit.is_none(),
            "mode": if *rank=="essential" {"required"} else if !capacity.configuration_valid {"invalid"} else if capacity.disabled.iter().any(|id|id==name) {"off"} else {"auto"},
            "reason": limit.map(|item| item.reason.clone()),
        }));
    }
    serde_json::json!({
        "tier": capacity.tier,
        "ram_kb": capacity.ram_kb,
        "cpu_count": capacity.cpu_count,
        "disk_free_bytes": capacity.disk_free_bytes,
        "notice": capacity.notice,
        "features": features,
        "configuration_valid":capacity.configuration_valid,
        "container_limited":capacity.container_limited,
        "parallel_jobs":capacity.parallel_jobs,"queue_capacity":capacity.queue_capacity,
        "runtime":capacity.runtime,
    })
}

/// Measured local headroom. Absent measurements stay unknown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Headroom {
    pub arch: Option<String>,
    pub memory_mib: Option<u64>,
    pub cpus: Option<u64>,
    pub free_disk_mib: Option<u64>,
    pub simulated: bool,
}

fn sample(raw: &str, key: &str) -> Option<u64> {
    raw.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        (parts.next() == Some(key)).then(|| parts.next()?.parse().ok())?
    })
}

pub(crate) fn headroom(home: &Home) -> Headroom {
    if let Ok(raw) = fs::read_to_string(stub_path(home)) {
        let arch = raw.lines().find_map(|line| {
            let mut parts = line.split_whitespace();
            (parts.next() == Some("arch")).then(|| parts.next())?
        });
        return Headroom {
            arch: arch
                .filter(|a| matches!(*a, "aarch64" | "x86_64"))
                .map(str::to_owned),
            memory_mib: sample(&raw, "ram_kb").map(|total| {
                sample(&raw, "available_kb").map_or(total, |free| free.min(total)) / 1024
            }),
            cpus: sample(&raw, "cpu_count"),
            free_disk_mib: sample(&raw, "disk_free_bytes").map(|b| b / (1024 * 1024)),
            simulated: true,
        };
    }
    let (total, available) = crate::observe::memory_kb();
    let cpus = crate::observe::cpu_count();
    let measured = measure(home);
    Headroom {
        arch: Some(std::env::consts::ARCH.to_owned()),
        memory_mib: total
            .filter(|t| *t > 0)
            .map(|_| available.map_or(measured.ram_kb, |free| free.min(measured.ram_kb)) / 1024),
        cpus: cpus.map(|_| measured.cpu_count as u64),
        free_disk_mib: crate::observe::filesystem_bytes(&home.root)
            .ok()
            .map(|v| v.1 / (1024 * 1024)),
        simulated: false,
    }
}

fn from_stub(home: &Home, raw: &str) -> Capacity {
    let mut ram_kb = 8 * GIB_KB;
    let mut cpu_count = 2;
    let mut disk_free_bytes = u64::MAX;
    for line in raw.lines() {
        let mut parts = line.split_whitespace();
        match (parts.next(), parts.next()) {
            (Some("ram_kb"), Some(value)) => ram_kb = value.parse().unwrap_or(ram_kb),
            (Some("cpu_count"), Some(value)) => cpu_count = value.parse().unwrap_or(cpu_count),
            (Some("disk_free_bytes"), Some(value)) => {
                disk_free_bytes = value.parse().unwrap_or(disk_free_bytes)
            }
            _ => {}
        }
    }
    build(home, ram_kb, cpu_count, disk_free_bytes)
}

fn build(home: &Home, ram_kb: u64, cpu_count: usize, disk_free_bytes: u64) -> Capacity {
    let large = ram_kb >= 8 * GIB_KB && cpu_count >= 4 && disk_free_bytes >= 2 * 1024 * 1024 * 1024;
    let tier = if ram_kb < 2 * GIB_KB {
        Tier::Survival
    } else if ram_kb < 6 * GIB_KB || cpu_count < 2 {
        Tier::Compact
    } else if large {
        Tier::Large
    } else {
        Tier::Full
    };
    let cfg = flags(home);
    let configuration_valid = cfg.is_ok();
    let flags = cfg.unwrap_or_default();
    let runtime = crate::factory::runtime_kind(home).map(str::to_owned);
    let mut limited = vec![];
    for &(id, label) in FEATURE_CATALOG {
        let rank = match label {
            "essential" => continue,
            "good" => Rank::Good,
            "nice" => Rank::Nice,
            "scaled" => Rank::Scaled,
            _ => Rank::Optional,
        };
        let reason = if !configuration_valid {
            Some("invalid features.json, check the device settings")
        } else if flags.disabled.iter().any(|name| name == id) {
            Some("disabled in features.json")
        } else if rank == Rank::Good && tier == Tier::Survival {
            Some("requires 2 GiB RAM")
        } else if rank == Rank::Nice && matches!(tier, Tier::Survival | Tier::Compact) {
            Some("requires 6 GiB RAM and 2 CPUs")
        } else if rank == Rank::Scaled && !large {
            Some("requires 8 GiB RAM, 4 CPUs and 2 GiB free storage")
        } else if id == "factory-parallel" && flags.max_parallel_jobs == Some(1) {
            Some("limited to one job in features.json")
        } else if disk_free_bytes < DISK_FREE_MIN
            && matches!(id, "backup" | "download" | "speech" | "factory-jobs")
        {
            Some("free storage is under 256 MiB")
        } else if id == "factory-jobs"
            && matches!(runtime.as_deref(), Some("docker" | "kata" | "gvisor"))
            && tier == Tier::Survival
        {
            Some("local containers require 2 GiB RAM, consider a remote OpenShell gateway")
        } else if id == "factory-jobs"
            && runtime.as_deref() == Some("kata")
            && (!large || flags.disabled.iter().any(|s| s == "factory-kata"))
        {
            Some("Kata requires an eligible large host and the factory-kata flag")
        } else if id == "factory-jobs"
            && runtime.as_deref() == Some("gvisor")
            && flags.disabled.iter().any(|s| s == "factory-gvisor")
        {
            Some("gVisor requires the factory-gvisor flag")
        } else if id == "factory-jobs" && ram_kb < 512 * 1024 {
            Some("requires 512 MiB RAM")
        } else {
            None
        };
        if let Some(reason) = reason {
            limited.push(Limit {
                feature: id.into(),
                reason: reason.into(),
                rank,
            });
        }
    }
    let mut capacity = Capacity {
        ram_kb,
        cpu_count,
        disk_free_bytes,
        tier,
        limited,
        notice: String::new(),
        configuration_valid,
        disabled: flags.disabled,
        parallel_jobs: 1,
        queue_capacity: 4,
        container_limited: false,
        runtime,
    };
    let workers = if !capacity.active("factory-jobs") {
        0
    } else if capacity.active("factory-parallel") {
        (cpu_count / 2)
            .min((ram_kb / (4 * GIB_KB)) as usize)
            .min((disk_free_bytes / (1024 * 1024 * 1024)) as usize)
            .min(flags.max_parallel_jobs.unwrap_or(4))
    } else {
        1
    };
    capacity.parallel_jobs = workers;
    capacity.queue_capacity = 4 * workers;
    capacity.notice = if capacity.limited.is_empty() {
        "All optional features are eligible. Policy and setup still apply.".into()
    } else {
        format!(
            "I am limiting these features based on device resources and settings: {}.",
            capacity
                .limited
                .iter()
                .map(|l| l.feature.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    capacity
}

const FEATURE_CATALOG: &[(&str, &str)] = &[
    ("files", "essential"),
    ("skills", "essential"),
    ("health", "essential"),
    ("disk", "essential"),
    ("network", "essential"),
    ("world", "essential"),
    ("memory", "essential"),
    ("reminders", "essential"),
    ("patrol", "essential"),
    ("packages", "essential"),
    ("capacity", "essential"),
    ("auth", "essential"),
    ("console", "essential"),
    ("a2a", "essential"),
    ("acp", "essential"),
    ("a2c", "essential"),
    ("factory-jobs", "optional"),
    ("factory-workflows", "optional"),
    ("factory-generation", "optional"),
    ("factory-events", "optional"),
    ("factory-publish", "optional"),
    ("factory-telemetry", "optional"),
    ("factory-parallel", "scaled"),
    ("factory-kata", "scaled"),
    ("factory-gvisor", "optional"),
    ("deployments", "optional"),
    ("browse", "good"),
    ("download", "good"),
    ("camera", "good"),
    ("screenshot", "good"),
    ("sound", "good"),
    ("clipboard", "good"),
    ("removable-disk", "good"),
    ("backup", "good"),
    ("guests", "good"),
    ("calendar", "good"),
    ("mail", "good"),
    ("wifi", "good"),
    ("scripts", "good"),
    ("code", "good"),
    ("speech", "nice"),
    ("encryption", "nice"),
    ("peers", "nice"),
    ("frontier", "nice"),
];

fn feature_actions(feature: &str) -> &'static [&'static str] {
    match feature {
        "factory-jobs" => &[
            "factory.execute",
            "factory.resume",
            "factory.event",
            "sandbox.create",
            "factory.build",
            "factory.test",
            "factory.prepare",
            "factory.submit",
            "factory.solve",
            "sandbox.run",
        ],
        "factory-workflows" => &[
            "factory.objective",
            "factory.schedule",
            "factory.rollout",
            "factory.memory",
            "factory.execute",
            "factory.event",
            "factory.resume",
        ],
        "factory-generation" => &["factory.solve"],
        "factory-events" => &["factory.event"],
        "factory-publish" => &["factory.publish"],
        "deployments" => &["factory.rollout", "agent.deploy", "agent.restart"],
        "browse" => &["browse.open"],
        "download" => &["file.download"],
        "camera" => &["cam.list", "cam.snap"],
        "screenshot" => &["screen.snap"],
        "sound" => &["audio.list", "audio.play"],
        "clipboard" => &["clip.read", "clip.write"],
        "removable-disk" => &["media.list", "media.copy_in", "media.copy_out"],
        "backup" => &["world.backup"],
        "guests" => &["guest.spawn", "guest.build", "guest.tell"],
        "calendar" => &["calendar.add", "calendar.list", "calendar.cancel"],
        "mail" => &[
            "mail.setup",
            "mail.status",
            "mail.send",
            "mail.list",
            "mail.read",
            "mail.delete",
        ],
        "wifi" => &["wifi.list", "wifi.join", "wifi.status"],
        "scripts" => &["script.run"],
        "code" => &["code.write", "code.run"],
        "speech" => &["speech.speak", "speech.listen"],
        "encryption" => &["crypt.enable"],
        "auth" => &[
            "auth.enable",
            "auth.status",
            "caller.add",
            "caller.list",
            "caller.revoke",
        ],
        "peers" => &[
            "peer.add",
            "peer.list",
            "peer.scan",
            "peer.ping",
            "peer.login",
            "peer.tell",
            "peer.status",
        ],
        "frontier" => &["mind.enhance"],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hardware_limits_and_overrides_only_reduce_admission() {
        let temp = tempfile::tempdir().unwrap();
        let home = Home::new(temp.path());
        let storage = 16 * 1024 * 1024 * 1024;
        let large = || build(&home, 16 * GIB_KB, 8, storage);
        assert_eq!(large().tier, Tier::Large);
        assert_eq!(large().queue_capacity, 16);
        assert_eq!(build(&home, 8 * GIB_KB, 4, storage).parallel_jobs, 2);
        assert_eq!(build(&home, 6 * GIB_KB, 2, storage).tier, Tier::Full);
        assert_eq!(build(&home, 2 * GIB_KB, 1, storage).tier, Tier::Compact);
        assert_eq!(
            build(&home, 16 * GIB_KB, 8, DISK_FREE_MIN - 1).parallel_jobs,
            0
        );
        let file = home.root.join("features.json");
        fs::write(
            &file,
            r#"{"disabled":["factory-publish","deployments"],"max_parallel_jobs":2}"#,
        )
        .unwrap();
        let cfg = large();
        assert_eq!(cfg.parallel_jobs, 2);
        assert!(cfg.allows("factory.publish").is_err());
        assert!(cfg.allows("agent.restart").is_err());
        assert!(cfg.allows("agent.stop").is_ok());
        assert_eq!(build(&home, 2 * GIB_KB, 2, storage).parallel_jobs, 1);
        for invalid in [
            r#"{"disabled":["auth"]}"#,
            r#"{"max_parallel_jobs":5}"#,
            r#"{"enable":["factory-jobs"]}"#,
            "bad",
        ] {
            fs::write(&file, invalid).unwrap();
            let c = large();
            assert!(!c.configuration_valid);
            assert_eq!(c.parallel_jobs, 0);
            assert!(c.allows("factory.execute").is_err());
            for tool in [
                "factory.status",
                "factory.cancel",
                "sandbox.remove",
                "crypt.disable",
                "agent.stop",
                "auth.enable",
            ] {
                assert!(c.allows(tool).is_ok());
            }
        }
        fs::write(&file, "{}").unwrap();
        assert_eq!(large().parallel_jobs, 4);
    }

    #[test]
    fn remote_work_and_local_execution_have_distinct_resource_floors() {
        let temp = tempfile::tempdir().unwrap();
        let home = Home::new(temp.path());
        let path = home.root.join("factory/runtime.json");
        fs::create_dir(path.parent().unwrap()).unwrap();
        let set = |backend: &str| {
            fs::write(&path,serde_json::json!({"backend":backend,"image":"worker","inline_python":true,"gateway":if backend=="openshell"{"local"}else{""}}).to_string()).unwrap();
        };
        let limit = |ram| build(&home, ram, 4, u64::MAX).parallel_jobs;
        set("openshell");
        assert_eq!(limit(512 * 1024 - 1), 0);
        assert_eq!(limit(512 * 1024), 1);
        set("docker");
        assert_eq!(limit(GIB_KB), 0);
        assert_eq!(limit(2 * GIB_KB), 1);
        set("gvisor");
        assert_eq!(limit(GIB_KB), 0);
        assert_eq!(limit(2 * GIB_KB), 1);
        fs::write(
            home.root.join("features.json"),
            r#"{"disabled":["factory-gvisor"]}"#,
        )
        .unwrap();
        assert_eq!(limit(8 * GIB_KB), 0);
        set("kata");
        assert_eq!(limit(7 * GIB_KB), 0);
        assert_eq!(limit(8 * GIB_KB), 2);
        fs::write(
            home.root.join("features.json"),
            r#"{"disabled":["factory-kata"]}"#,
        )
        .unwrap();
        assert_eq!(limit(8 * GIB_KB), 0);
    }

    #[test]
    fn survival_stub_limits_scripts_and_speech() {
        let root = std::env::temp_dir().join(format!("useless-capacity-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("mind")).unwrap();
        fs::create_dir_all(root.join("workspace")).unwrap();
        fs::write(root.join("capacity.stub"), "ram_kb 1048576\ncpu_count 1\n").unwrap();
        let home = Home::new(&root);
        let capacity = measure(&home);
        assert_eq!(capacity.tier, Tier::Survival);
        assert!(capacity.notice.contains("limiting"));
        assert!(allows(&home, "script.run").is_err());
        assert!(allows(&home, "speech.listen").is_err());
        assert!(allows(&home, "auth.enable").is_ok());
        assert!(allows(&home, "caller.add").is_ok());
        assert!(allows(&home, "file.read").is_ok());
        let board = board(&home);
        assert_eq!(board["tier"], "survival");
        let features = board["features"].as_array().unwrap();
        assert!(features
            .iter()
            .any(|item| item["name"] == "auth" && item["active"] == true));
        assert!(features
            .iter()
            .any(|item| item["name"] == "scripts" && item["active"] == false));
        assert!(features
            .iter()
            .any(|item| item["name"] == "a2a" && item["active"] == true));
        let _ = fs::remove_dir_all(&root);
    }
}
