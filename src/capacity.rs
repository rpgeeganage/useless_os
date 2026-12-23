use crate::state::Home;
use serde::{Deserialize, Serialize};
use std::fs;

const GIB_KB: u64 = 1024 * 1024;
const DISK_FREE_MIN: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Rank {
    Essential,
    Good,
    Nice,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tier {
    Survival,
    Compact,
    Full,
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
    let health = crate::observe::health_status();
    let ram_kb = health.memory_total_kb.unwrap_or(8 * GIB_KB);
    let cpu_count = health.cpu_count.unwrap_or(2);
    let disk_free_bytes = crate::observe::disk_status(
        &home.owner_workspace_dir(),
        &home.owner_workspace_dir(),
        ".",
    )
    .map(|disk| disk.filesystem_free_bytes)
    .unwrap_or(u64::MAX);
    build(ram_kb, cpu_count, disk_free_bytes)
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
    if stub_path(home).exists() {
        return remember(home);
    }
    if let Ok(raw) = fs::read(snapshot_path(home)) {
        if let Ok(capacity) = serde_json::from_slice(&raw) {
            return capacity;
        }
    }
    remember(home)
}

pub fn read(home: &Home) -> Result<String, String> {
    serde_json::to_string_pretty(&remember(home)).map_err(|err| err.to_string())
}

pub fn allows(home: &Home, action: &str) -> Result<(), String> {
    let capacity = current(home);
    if let Some(limit) = capacity
        .limited
        .iter()
        .find(|limit| feature_actions(&limit.feature).contains(&action))
    {
        return Err(format!(
            "limited on this machine: {}. {}",
            limit.feature, limit.reason
        ));
    }
    Ok(())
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
    })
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
    let _ = home;
    build(ram_kb, cpu_count, disk_free_bytes)
}

fn build(ram_kb: u64, cpu_count: usize, disk_free_bytes: u64) -> Capacity {
    let tier = if ram_kb < 2 * GIB_KB {
        Tier::Survival
    } else if ram_kb < 6 * GIB_KB || cpu_count < 2 {
        Tier::Compact
    } else {
        Tier::Full
    };
    let mut limited = Vec::new();
    if matches!(tier, Tier::Survival) {
        for feature in GOOD_FEATURES {
            limited.push(Limit {
                feature: (*feature).into(),
                rank: Rank::Good,
                reason: format!(
                    "this machine has {} MiB of memory, so good-to-have features stay off",
                    ram_kb / 1024
                ),
            });
        }
    }
    if !matches!(tier, Tier::Full) {
        for feature in NICE_FEATURES {
            limited.push(Limit {
                feature: (*feature).into(),
                rank: Rank::Nice,
                reason: format!(
                    "this machine has {} MiB of memory and {} CPU(s), so nice-to-have features stay off",
                    ram_kb / 1024,
                    cpu_count
                ),
            });
        }
    }
    if disk_free_bytes < DISK_FREE_MIN {
        for feature in ["backup", "download", "speech"] {
            if !limited.iter().any(|limit| limit.feature == feature) {
                limited.push(Limit {
                    feature: feature.into(),
                    rank: Rank::Good,
                    reason: "free disk is under 256 MiB".into(),
                });
            }
        }
    }
    let notice = if limited.is_empty() {
        "This machine has enough capacity for every feature in this cut.".into()
    } else {
        let names: Vec<&str> = limited.iter().map(|limit| limit.feature.as_str()).collect();
        format!(
            "I am limiting these features, since this machine does not have enough capacity: {}.",
            names.join(", ")
        )
    };
    Capacity {
        ram_kb,
        cpu_count,
        disk_free_bytes,
        tier,
        limited,
        notice,
    }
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

const GOOD_FEATURES: &[&str] = &[
    "browse",
    "download",
    "camera",
    "screenshot",
    "sound",
    "clipboard",
    "removable-disk",
    "backup",
    "guests",
    "calendar",
    "mail",
    "wifi",
    "scripts",
    "code",
];

const NICE_FEATURES: &[&str] = &["speech", "encryption", "peers", "frontier"];

fn feature_actions(feature: &str) -> &'static [&'static str] {
    match feature {
        "browse" => &["browse.open"],
        "download" => &["file.download"],
        "camera" => &["cam.list", "cam.snap"],
        "screenshot" => &["screen.snap"],
        "sound" => &["audio.list", "audio.play"],
        "clipboard" => &["clip.read", "clip.write"],
        "removable-disk" => &["media.list", "media.copy_in", "media.copy_out"],
        "backup" => &["world.backup"],
        "guests" => &[
            "guest.spawn",
            "guest.build",
            "guest.tell",
            "guest.list",
            "guest.kill",
        ],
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
        "encryption" => &["crypt.enable", "crypt.status", "crypt.unlock"],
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
