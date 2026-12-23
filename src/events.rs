use crate::state::{Home, StateError};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct Device {
    pub kind: String,
    pub name: String,
    pub state: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceEvent {
    pub seq: u64,
    pub kind: String,
    pub name: String,
    pub notice: String,
}

pub fn events_path(home: &Home) -> std::path::PathBuf {
    home.mind_dir().join("events.jsonl")
}

pub fn snapshot_path(home: &Home) -> std::path::PathBuf {
    home.mind_dir().join("devices.json")
}

pub fn stub_path(home: &Home) -> std::path::PathBuf {
    home.root.join("devices.stub")
}

pub fn scan(home: &Home) -> Vec<Device> {
    if stub_path(home).exists() {
        return read_stub(&stub_path(home));
    }
    let mut devices = Vec::new();
    devices.extend(usb_devices());
    devices.extend(disk_devices());
    devices.extend(net_devices());
    for flipper in crate::flipper::discover_names(home) {
        devices.push(Device {
            kind: "flipper".into(),
            name: flipper,
            state: "attached".into(),
        });
    }
    devices.sort();
    devices.dedup();
    devices
}

pub fn attached_names(home: &Home) -> Vec<String> {
    scan(home)
        .into_iter()
        .filter(|device| device.kind != "net" || device.state == "up")
        .filter(|device| device.kind != "net")
        .map(|device| device.name)
        .collect()
}

pub fn list_usb(home: &Home) -> Result<String, StateError> {
    let devices: Vec<Device> = scan(home)
        .into_iter()
        .filter(|device| device.kind == "usb" || device.kind == "flipper")
        .collect();
    Ok(serde_json::to_string_pretty(&devices)?)
}

pub fn list_events(home: &Home) -> Result<String, StateError> {
    Ok(serde_json::to_string_pretty(&load_events(home)?)?)
}

pub fn load_events(home: &Home) -> Result<Vec<DeviceEvent>, StateError> {
    let path = events_path(home);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let file = fs::File::open(path)?;
    let mut events = Vec::new();
    for line in BufReader::new(file).lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        events.push(serde_json::from_str(&line)?);
    }
    Ok(events)
}

pub fn events_after(home: &Home, after: u64) -> Result<Vec<DeviceEvent>, StateError> {
    Ok(load_events(home)?
        .into_iter()
        .filter(|event| event.seq > after)
        .collect())
}

pub fn notice(
    home: &Home,
    kind: &str,
    name: &str,
    notice: &str,
) -> Result<DeviceEvent, StateError> {
    home.ensure_layout()?;
    append_event(home, kind, name, notice)
}

pub fn watch(home: Home) {
    thread::spawn(move || {
        let _ = record_baseline(&home);
        loop {
            if let Ok(fresh) = scan_and_record(&home) {
                for event in fresh {
                    let _ = crate::world::note_watch(&home, &event.notice);
                }
            }
            let _ = crate::patrol::tick(&home);
            thread::sleep(Duration::from_secs(2));
        }
    });
}

pub fn record_baseline(home: &Home) -> Result<(), StateError> {
    home.ensure_layout()?;
    let devices = scan(home);
    fs::write(snapshot_path(home), serde_json::to_vec_pretty(&devices)?)?;
    let _ = crate::journal::sync_stub_sources(home, &devices);
    Ok(())
}

pub fn scan_and_record(home: &Home) -> Result<Vec<DeviceEvent>, StateError> {
    home.ensure_layout()?;
    let current = scan(home);
    let previous = load_snapshot(home).unwrap_or_default();
    let mut fresh = Vec::new();
    let prev_keys: BTreeSet<_> = previous.iter().cloned().collect();
    let curr_keys: BTreeSet<_> = current.iter().cloned().collect();
    for device in current.iter().filter(|device| !prev_keys.contains(*device)) {
        if let Some(notice) = attach_notice(device) {
            fresh.push(append_event(home, &device.kind, &device.name, &notice)?);
        }
    }
    for device in previous
        .iter()
        .filter(|device| !curr_keys.contains(*device))
    {
        if let Some(notice) = detach_notice(device) {
            fresh.push(append_event(
                home,
                &format!("{}.detach", device.kind),
                &device.name,
                &notice,
            )?);
        }
        crate::agentjob::on_device_left(home, &device.name);
    }
    fs::write(snapshot_path(home), serde_json::to_vec_pretty(&current)?)?;
    let _ = crate::journal::sync_stub_sources(home, &current);
    crate::agentjob::on_devices(home, &current);
    Ok(fresh)
}

fn load_snapshot(home: &Home) -> Result<Vec<Device>, StateError> {
    let path = snapshot_path(home);
    if !path.exists() {
        return Ok(Vec::new());
    }
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

fn append_event(
    home: &Home,
    kind: &str,
    name: &str,
    notice: &str,
) -> Result<DeviceEvent, StateError> {
    let seq = load_events(home)?
        .last()
        .map(|event| event.seq + 1)
        .unwrap_or(1);
    let event = DeviceEvent {
        seq,
        kind: kind.into(),
        name: name.into(),
        notice: notice.into(),
    };
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(events_path(home))?;
    writeln!(file, "{}", serde_json::to_string(&event)?)?;
    Ok(event)
}

fn attach_notice(device: &Device) -> Option<String> {
    match device.kind.as_str() {
        "usb" | "flipper" | "disk" => Some(format!(
            "There is a connected device: {}. Do you want me to show them?",
            device.name
        )),
        "net" if device.state == "up" => Some(format!("Network {} is up.", device.name)),
        "net" if device.state == "down" => Some(format!("Network {} is down.", device.name)),
        _ => None,
    }
}

fn detach_notice(device: &Device) -> Option<String> {
    match device.kind.as_str() {
        "usb" | "flipper" | "disk" => Some(format!("{} was disconnected.", device.name)),
        "net" => Some(format!("Network {} changed.", device.name)),
        _ => None,
    }
}

fn read_stub(path: &Path) -> Vec<Device> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut devices = Vec::new();
    for line in raw.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let kind = parts.next().unwrap_or("usb").to_string();
        let state = if kind == "net" {
            parts.next_back().unwrap_or("up").to_string()
        } else {
            "attached".into()
        };
        let name = parts.collect::<Vec<_>>().join(" ");
        if name.is_empty() {
            continue;
        }
        devices.push(Device { kind, name, state });
    }
    devices.sort();
    devices
}

fn usb_devices() -> Vec<Device> {
    let mut devices = Vec::new();
    let sys = Path::new("/sys/bus/usb/devices");
    if sys.exists() {
        if let Ok(entries) = fs::read_dir(sys) {
            for entry in entries.flatten() {
                let path = entry.path();
                let product = read_trim(path.join("product"));
                let vendor = read_trim(path.join("idVendor"));
                if vendor.is_empty() {
                    continue;
                }
                let class = read_trim(path.join("bDeviceClass"));
                if class == "09" {
                    continue;
                }
                let name = if product.is_empty() {
                    format!("USB {}:{}", vendor, read_trim(path.join("idProduct")))
                } else {
                    product
                };
                if name.to_ascii_lowercase().contains("hub") {
                    continue;
                }
                devices.push(Device {
                    kind: "usb".into(),
                    name,
                    state: "attached".into(),
                });
            }
        }
        return devices;
    }
    if cfg!(target_os = "macos") {
        if let Ok(output) = Command::new("ioreg")
            .args(["-p", "IOUSB", "-l", "-w0"])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            for line in text.lines() {
                if let Some(name) = ioreg_name(line) {
                    if name.to_ascii_lowercase().contains("hub") {
                        continue;
                    }
                    devices.push(Device {
                        kind: "usb".into(),
                        name,
                        state: "attached".into(),
                    });
                }
            }
        }
    }
    devices
}

fn disk_devices() -> Vec<Device> {
    let mut devices = Vec::new();
    let sys = Path::new("/sys/block");
    if sys.exists() {
        if let Ok(entries) = fs::read_dir(sys) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with("loop") || name.starts_with("ram") || name.starts_with("sr") {
                    continue;
                }
                let removable = read_trim(entry.path().join("removable"));
                if removable == "1" {
                    devices.push(Device {
                        kind: "disk".into(),
                        name,
                        state: "attached".into(),
                    });
                }
            }
        }
    }
    devices
}

fn net_devices() -> Vec<Device> {
    crate::observe::net_status()
        .interfaces
        .into_iter()
        .filter(|iface| iface.name != "lo")
        .map(|iface| Device {
            kind: "net".into(),
            name: iface.name,
            state: iface.state,
        })
        .collect()
}

fn read_trim(path: std::path::PathBuf) -> String {
    fs::read_to_string(path)
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn ioreg_name(line: &str) -> Option<String> {
    let line = line.trim();
    if !line.contains("\"USB Product Name\"") && !line.contains("\"kUSBProductString\"") {
        return None;
    }
    let start = line.rfind('=')?;
    let value = line[start + 1..].trim().trim_matches('"').trim();
    if value.is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stub_attach_creates_a_show_them_notice() {
        let root = std::env::temp_dir().join(format!("useless-events-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("mind")).unwrap();
        let home = Home::new(&root);
        fs::write(stub_path(&home), "").unwrap();
        record_baseline(&home).unwrap();
        fs::write(stub_path(&home), "usb Flipper Zero\n").unwrap();
        let events = scan_and_record(&home).unwrap();
        assert_eq!(events.len(), 1);
        assert!(events[0].notice.contains("connected device"));
        assert!(events[0].notice.contains("Do you want me to show them?"));
        let _ = fs::remove_dir_all(&root);
    }
}
