use crate::state::{GuestRecord, Home, StateError};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

const DISK_FREE_MIN: u64 = 256 * 1024 * 1024;
const MEMORY_FREE_MIN_KB: u64 = 128 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Patrol {
    pub unix: u64,
    pub health: String,
    pub notices: Vec<String>,
    pub disk_free_bytes: u64,
    pub reminders_due: usize,
    pub guests_dead: Vec<String>,
    pub model_resident: bool,
}

pub fn patrol_path(home: &Home) -> std::path::PathBuf {
    home.mind_dir().join("patrol.json")
}

pub fn keys_path(home: &Home) -> std::path::PathBuf {
    home.mind_dir().join("patrol.keys")
}

pub fn read(home: &Home) -> Result<String, String> {
    let patrol = snapshot(home).map_err(|err| err.to_string())?;
    serde_json::to_string_pretty(&patrol).map_err(|err| err.to_string())
}

pub fn tick(home: &Home) -> Result<Vec<String>, StateError> {
    home.ensure_layout()?;
    crate::model::supervise(home);
    let now = now_unix();
    let mut found: Vec<(String, String)> = Vec::new();

    let disk = crate::observe::disk_status(
        &home.owner_workspace_dir(),
        &home.owner_workspace_dir(),
        ".",
    )
    .unwrap_or(crate::observe::DiskStatus {
        filesystem_total_bytes: 0,
        filesystem_free_bytes: u64::MAX,
        workspace_used_bytes: 0,
        path: ".".into(),
        path_used_bytes: 0,
    });
    if disk.filesystem_total_bytes > 0 {
        let low = disk.filesystem_free_bytes < DISK_FREE_MIN
            || disk.filesystem_free_bytes * 20 < disk.filesystem_total_bytes;
        if low {
            found.push((
                "disk-low".into(),
                format!(
                    "Disk space is low. {} bytes remain.",
                    disk.filesystem_free_bytes
                ),
            ));
        }
    }

    let health = crate::observe::health_status();
    if let Some(available) = health.memory_available_kb {
        if available < MEMORY_FREE_MIN_KB {
            found.push((
                "memory-low".into(),
                format!("Memory is low. {available} KB remain."),
            ));
        }
    }

    if model_expected(home) && !crate::model::usable(home) {
        found.push((
            "model-down".into(),
            "The local model is not resident.".into(),
        ));
    }

    let guests = home.load_guests().unwrap_or_default();
    let mut dead = Vec::new();
    for guest in guests {
        if guest.stopped {
            continue;
        }
        if guest.alive && !guest_running(&guest) {
            dead.push(guest.name.clone());
            found.push((
                format!("guest-dead:{}", guest.name),
                format!("Guest {} is not running.", guest.name),
            ));
        }
        fire_reminders(home, Some(&guest.name), now, &mut found)?;
        fire_calendar(home, Some(&guest.name), now, &mut found)?;
    }
    fire_reminders(home, None, now, &mut found)?;
    fire_calendar(home, None, now, &mut found)?;

    let previous = load_keys(home);
    let mut keys = BTreeSet::new();
    let mut notices = Vec::new();
    for (key, notice) in &found {
        keys.insert(key.clone());
        notices.push(notice.clone());
        if !previous.contains(key) {
            let _ = crate::events::notice(home, "patrol", key, notice);
            let _ = crate::world::note_watch(home, notice);
        }
    }

    let snapshot = Patrol {
        unix: now,
        health: if keys.is_empty() {
            "ok".into()
        } else {
            "watch".into()
        },
        notices: notices.clone(),
        disk_free_bytes: disk.filesystem_free_bytes,
        reminders_due: crate::remind::due_unfired(home, now)
            .map(|items| items.len())
            .unwrap_or(0),
        guests_dead: dead,
        model_resident: crate::model::usable(home),
    };
    fs::write(patrol_path(home), serde_json::to_vec_pretty(&snapshot)?)?;
    fs::write(
        keys_path(home),
        keys.iter().cloned().collect::<Vec<_>>().join("\n"),
    )?;
    crate::agentjob::tick_watches(home);
    crate::agentjob::feed_questions(home);
    Ok(notices)
}

pub fn snapshot(home: &Home) -> Result<Patrol, StateError> {
    let path = patrol_path(home);
    if path.exists() {
        return Ok(serde_json::from_slice(&fs::read(path)?)?);
    }
    let _ = tick(home)?;
    if path.exists() {
        return Ok(serde_json::from_slice(&fs::read(path)?)?);
    }
    Ok(Patrol::default())
}

fn fire_reminders(
    home: &Home,
    guest: Option<&str>,
    now: u64,
    found: &mut Vec<(String, String)>,
) -> Result<(), StateError> {
    let reminder_home = match guest {
        Some(name) => Home::for_guest(&home.root, name),
        None => Home::new(&home.root),
    };
    for reminder in crate::remind::due_unfired(&reminder_home, now)? {
        let key = match guest {
            Some(name) => format!("remind:{name}:{}", reminder.id),
            None => format!("remind:{}", reminder.id),
        };
        let notice = match guest {
            Some(name) => format!("Guest {name} reminder {}: {}", reminder.id, reminder.text),
            None => format!("Reminder {}: {}", reminder.id, reminder.text),
        };
        found.push((key, notice));
        crate::remind::mark_fired(&reminder_home, &reminder.id)?;
    }
    Ok(())
}

fn fire_calendar(
    home: &Home,
    guest: Option<&str>,
    now: u64,
    found: &mut Vec<(String, String)>,
) -> Result<(), StateError> {
    let calendar_home = match guest {
        Some(name) => Home::for_guest(&home.root, name),
        None => Home::new(&home.root),
    };
    let events = crate::calendar::due_unfired(&calendar_home, now).unwrap_or_default();
    for event in events {
        let key = match guest {
            Some(name) => format!("calendar:{name}:{}", event.id),
            None => format!("calendar:{}", event.id),
        };
        let notice = match guest {
            Some(name) => format!("Guest {name} calendar {}: {}", event.id, event.title),
            None => format!("Calendar {}: {}", event.id, event.title),
        };
        found.push((key, notice));
        let _ = crate::calendar::mark_fired(&calendar_home, &event.id);
    }
    Ok(())
}

fn model_expected(home: &Home) -> bool {
    let path = home.llm_state_path();
    let Ok(raw) = fs::read_to_string(path) else {
        return false;
    };
    raw.contains("\"llama.cpp\"")
}

fn guest_running(guest: &GuestRecord) -> bool {
    if guest.pid == 0 {
        return false;
    }
    unsafe { libc::kill(guest.pid as i32, 0) == 0 }
}

fn load_keys(home: &Home) -> BTreeSet<String> {
    fs::read_to_string(keys_path(home))
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn due_reminder_becomes_a_notice() {
        let root = std::env::temp_dir().join(format!("useless-patrol-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("mind")).unwrap();
        fs::create_dir_all(root.join("workspace")).unwrap();
        let home = Home::new(&root);
        crate::remind::set(&home, Some("now"), Some("1000000000 past job")).unwrap();
        let notices = tick(&home).unwrap();
        assert!(
            notices.iter().any(|notice| notice.contains("past job")),
            "{notices:?}"
        );
        let events = crate::events::load_events(&home).unwrap();
        assert!(events.iter().any(|event| event.notice.contains("past job")));
        let _ = fs::remove_dir_all(&root);
    }
}
