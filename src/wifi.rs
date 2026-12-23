use crate::state::Home;
use serde::Serialize;
use std::fs;
use std::process::{Command, Stdio};

#[derive(Serialize)]
struct Network {
    ssid: String,
    state: String,
}

pub fn stub_path(home: &Home) -> std::path::PathBuf {
    home.root.join("wifi.stub")
}

pub fn list(home: &Home) -> Result<String, String> {
    if stub_path(home).exists() {
        let raw = fs::read_to_string(stub_path(home)).unwrap_or_default();
        let networks: Vec<Network> = raw
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| Network {
                ssid: line.trim().into(),
                state: "available".into(),
            })
            .collect();
        return serde_json::to_string_pretty(&networks).map_err(|err| err.to_string());
    }
    if which("nmcli") {
        let output = Command::new("nmcli")
            .args(["-t", "-f", "SSID,SIGNAL", "device", "wifi", "list"])
            .stdin(Stdio::null())
            .output()
            .map_err(|err| err.to_string())?;
        return Ok(String::from_utf8_lossy(&output.stdout).to_string());
    }
    if cfg!(target_os = "macos") && macos_networksetup() {
        let device = macos_wifi_device()?;
        let output = Command::new("/usr/sbin/networksetup")
            .args(["-listpreferredwirelessnetworks", &device])
            .stdin(Stdio::null())
            .output()
            .map_err(|err| err.to_string())?;
        return Ok(String::from_utf8_lossy(&output.stdout).to_string());
    }
    Err("no Wi-Fi manager is available on this machine".into())
}

pub fn status(home: &Home) -> Result<String, String> {
    let manager = if stub_path(home).exists() {
        "stub"
    } else if which("nmcli") {
        "nmcli"
    } else if cfg!(target_os = "macos") && macos_networksetup() {
        "networksetup"
    } else {
        "none"
    };
    let joined = if stub_path(home).exists() {
        fs::read_to_string(home.mind_dir().join("wifi.joined")).unwrap_or_default()
    } else if manager == "nmcli" {
        Command::new("nmcli")
            .args(["-t", "-f", "ACTIVE,SSID", "device", "wifi"])
            .stdin(Stdio::null())
            .output()
            .ok()
            .map(|output| {
                String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .find_map(|line| line.strip_prefix("yes:").map(|ssid| ssid.to_string()))
                    .unwrap_or_default()
            })
            .unwrap_or_default()
    } else if manager == "networksetup" {
        let device = macos_wifi_device().unwrap_or_else(|_| "en0".into());
        Command::new("/usr/sbin/networksetup")
            .args(["-getairportnetwork", &device])
            .stdin(Stdio::null())
            .output()
            .ok()
            .map(|output| {
                let text = String::from_utf8_lossy(&output.stdout);
                let line = text.trim();
                if line.to_ascii_lowercase().contains("not associated") {
                    String::new()
                } else {
                    line.trim_start_matches("Current Wi-Fi Network: ")
                        .to_string()
                }
            })
            .unwrap_or_default()
    } else {
        String::new()
    };
    serde_json::to_string_pretty(&serde_json::json!({
        "manager": manager,
        "joined": joined.trim(),
        "passphrase_stored": crate::secret::stored(home, "wifi"),
    }))
    .map_err(|err| err.to_string())
}

pub fn join(home: &Home, target: Option<&str>) -> Result<String, String> {
    let ssid = target.unwrap_or("").trim();
    if ssid.is_empty() || ssid.len() > 64 {
        return Err("Wi-Fi name is required".into());
    }
    if stub_path(home).exists() {
        fs::write(home.mind_dir().join("wifi.joined"), ssid).map_err(|err| err.to_string())?;
        return Ok(format!("joined {ssid}"));
    }
    let password = fs::read_to_string(home.secrets_dir().join("wifi.key")).unwrap_or_default();
    if which("nmcli") {
        let mut command = Command::new("nmcli");
        command.args(["device", "wifi", "connect", ssid]);
        if !password.trim().is_empty() {
            command.args(["password", password.trim()]);
        }
        let output = command
            .stdin(Stdio::null())
            .output()
            .map_err(|err| err.to_string())?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
        }
        return Ok(format!("joined {ssid}"));
    }
    if cfg!(target_os = "macos") && macos_networksetup() {
        let device = macos_wifi_device()?;
        let mut command = Command::new("/usr/sbin/networksetup");
        command.args(["-setairportnetwork", &device, ssid]);
        if !password.trim().is_empty() {
            command.arg(password.trim());
        }
        let output = command
            .stdin(Stdio::null())
            .output()
            .map_err(|err| err.to_string())?;
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let lowered = text.to_ascii_lowercase();
        if !output.status.success()
            || lowered.contains("error")
            || lowered.contains("fail")
            || lowered.contains("could not")
        {
            return Err(if text.trim().is_empty() {
                format!("could not join {ssid}")
            } else {
                text.trim().to_string()
            });
        }
        let current = Command::new("/usr/sbin/networksetup")
            .args(["-getairportnetwork", &device])
            .stdin(Stdio::null())
            .output()
            .map_err(|err| err.to_string())?;
        let now = String::from_utf8_lossy(&current.stdout);
        if !now.contains(ssid) {
            return Err(format!("could not join {ssid}"));
        }
        return Ok(format!("joined {ssid}"));
    }
    Err("no Wi-Fi manager is available on this machine".into())
}

fn macos_networksetup() -> bool {
    std::path::Path::new("/usr/sbin/networksetup").is_file() || which("networksetup")
}

fn macos_wifi_device() -> Result<String, String> {
    let output = Command::new("/usr/sbin/networksetup")
        .arg("-listallhardwareports")
        .stdin(Stdio::null())
        .output()
        .map_err(|err| err.to_string())?;
    let text = String::from_utf8_lossy(&output.stdout);
    let mut wifi = false;
    for line in text.lines() {
        if line.contains("Wi-Fi") || line.contains("AirPort") {
            wifi = true;
        } else if wifi {
            if let Some(device) = line.strip_prefix("Device: ") {
                return Ok(device.trim().to_string());
            }
        }
    }
    Ok("en0".into())
}

fn which(name: &str) -> bool {
    Command::new("sh")
        .args(["-c", &format!("command -v {name} >/dev/null 2>&1")])
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}
