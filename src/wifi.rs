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
    Err("no Wi-Fi manager is available on this machine".into())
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
    Err("no Wi-Fi manager is available on this machine".into())
}

fn which(name: &str) -> bool {
    Command::new("sh")
        .args(["-c", &format!("command -v {name} >/dev/null 2>&1")])
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}
