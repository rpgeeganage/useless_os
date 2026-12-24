use crate::state::Home;
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const PINS: &[&str] = &["PA7", "PA6", "PA4", "PB3", "PB2", "PC3", "PC1", "PC0"];
const IR_PROTOCOLS: &[&str] = &[
    "NEC",
    "NECext",
    "NEC42",
    "NEC42ext",
    "Samsung32",
    "RC6",
    "RC5",
    "RC5X",
    "SIRC",
    "SIRC15",
    "SIRC20",
    "Kaseikyo",
    "RCA",
];
const IR_REMOTES: &[&str] = &["tv", "audio", "ac", "projector"];
const BUTTONS: &[&str] = &["up", "down", "left", "right", "back", "ok"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlipperDevice {
    pub name: String,
    pub transport: String,
    pub port: Option<String>,
    pub linked: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ConsoleState {
    prompt: String,
    reply: String,
}

pub fn list(home: &Home) -> Result<String, String> {
    let devices = discover(home);
    serde_json::to_string_pretty(&devices).map_err(|err| err.to_string())
}

pub fn discover_names(home: &Home) -> Vec<String> {
    discover(home)
        .into_iter()
        .map(|device| device.name)
        .collect()
}

pub fn status(home: &Home) -> Result<String, String> {
    if stub_enabled(home) {
        return Ok(stub_status());
    }
    let port = usb_port(home)?;
    let device = cli(&port, "info device", Duration::from_secs(4))?;
    let power = cli(&port, "info power", Duration::from_secs(4))?;
    let bluetooth = cli(&port, "bt hci_info", Duration::from_secs(4)).unwrap_or_default();
    Ok(format!(
        "{{\n  \"port\": {},\n  \"device\": {},\n  \"power\": {},\n  \"bluetooth\": {}\n}}",
        json_str(&port),
        json_str(device.trim()),
        json_str(power.trim()),
        json_str(bluetooth.trim())
    ))
}

pub fn storage(home: &Home, target: Option<&str>) -> Result<String, String> {
    let path = flipper_path(target.unwrap_or("/ext"))?;
    if stub_enabled(home) {
        return Ok(format!(
            "{{\n  \"path\": {},\n  \"listing\": \"[D] nfc infrared subghz\",\n  \"stub\": true\n}}",
            json_str(&path)
        ));
    }
    let port = usb_port(home)?;
    let listing = cli(
        &port,
        &format!("storage list {path}"),
        Duration::from_secs(5),
    )?;
    Ok(format!(
        "{{\n  \"path\": {},\n  \"listing\": {}\n}}",
        json_str(&path),
        json_str(listing.trim())
    ))
}

pub fn gpio(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    let pin = gpio_pin(target)?;
    let op = text.unwrap_or("read").trim().to_ascii_lowercase();
    let command = match op.as_str() {
        "read" => format!("gpio read {pin}"),
        "in" | "input" => format!("gpio mode {pin} 0"),
        "out" | "output" => format!("gpio mode {pin} 1"),
        "set 0" | "0" => format!("gpio set {pin} 0"),
        "set 1" | "1" => format!("gpio set {pin} 1"),
        _ => return Err("gpio text must be read, in, out, set 0, or set 1".into()),
    };
    if stub_enabled(home) {
        return Ok(format!(
            "{{\n  \"pin\": {},\n  \"op\": {},\n  \"value\": \"0\",\n  \"stub\": true\n}}",
            json_str(&pin),
            json_str(&op)
        ));
    }
    let port = usb_port(home)?;
    let reply = cli(&port, &command, Duration::from_secs(4))?;
    Ok(format!(
        "{{\n  \"pin\": {},\n  \"op\": {},\n  \"reply\": {}\n}}",
        json_str(&pin),
        json_str(&op),
        json_str(reply.trim())
    ))
}

pub fn nfc_read(home: &Home) -> Result<String, String> {
    if stub_enabled(home) {
        return Ok(
            "{\n  \"protocol\": \"ISO14443-3A\",\n  \"uid\": \"04 AABBCCDD\",\n  \"stub\": true\n}"
                .into(),
        );
    }
    let port = usb_port(home)?;
    let _ = cli(&port, "nfc", Duration::from_secs(4))?;
    let scan = cli_interrupt(&port, "scanner", Duration::from_secs(4))?;
    let _ = cli(&port, "exit", Duration::from_secs(3));
    Ok(format!(
        "{{\n  \"port\": {},\n  \"scan\": {}\n}}",
        json_str(&port),
        json_str(scan.trim())
    ))
}

pub fn nfc_write(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    let path = flipper_path(target.ok_or_else(|| "nfc file path is required".to_string())?)?;
    if !path.ends_with(".nfc") {
        return Err("nfc write needs a .nfc file on the Flipper".into());
    }
    let mode = text.unwrap_or("emulate").trim().to_ascii_lowercase();
    if mode != "emulate" && mode != "write" {
        return Err("nfc write text must be emulate or write".into());
    }
    if stub_enabled(home) {
        return Ok(format!(
            "{{\n  \"path\": {},\n  \"mode\": {},\n  \"stub\": true\n}}",
            json_str(&path),
            json_str(&mode)
        ));
    }
    let port = usb_port(home)?;
    let _ = cli(&port, "nfc", Duration::from_secs(4))?;
    let command = format!("emulate -f {path}");
    let reply = cli_interrupt(&port, &command, Duration::from_secs(4))?;
    let _ = cli(&port, "exit", Duration::from_secs(3));
    Ok(format!(
        "{{\n  \"path\": {},\n  \"mode\": {},\n  \"reply\": {}\n}}",
        json_str(&path),
        json_str(&mode),
        json_str(reply.trim())
    ))
}

pub fn ir(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    let mode = target.unwrap_or("rx").trim().to_ascii_lowercase();
    match mode.as_str() {
        "rx" => {
            if stub_enabled(home) {
                return Ok(
                    "{\n  \"mode\": \"rx\",\n  \"protocol\": \"NEC\",\n  \"stub\": true\n}".into(),
                );
            }
            let port = usb_port(home)?;
            let reply = cli_interrupt(&port, "ir rx", Duration::from_secs(4))?;
            Ok(format!(
                "{{\n  \"mode\": \"rx\",\n  \"reply\": {}\n}}",
                json_str(reply.trim())
            ))
        }
        "tx" => {
            let payload = text.ok_or_else(|| {
                "ir tx needs protocol address command, or remote signal".to_string()
            })?;
            let command = ir_tx_command(payload)?;
            if stub_enabled(home) {
                return Ok(format!(
                    "{{\n  \"mode\": \"tx\",\n  \"command\": {},\n  \"stub\": true\n}}",
                    json_str(&command)
                ));
            }
            let port = usb_port(home)?;
            let reply = cli(&port, &command, Duration::from_secs(4))?;
            Ok(format!(
                "{{\n  \"mode\": \"tx\",\n  \"reply\": {}\n}}",
                json_str(reply.trim())
            ))
        }
        _ => Err("ir target must be rx or tx".into()),
    }
}

pub fn subghz(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    let mode = target.unwrap_or("rx").trim().to_ascii_lowercase();
    match mode.as_str() {
        "rx" => {
            let freq = subghz_freq(text.unwrap_or("433920000"))?;
            if stub_enabled(home) {
                return Ok(format!(
                    "{{\n  \"mode\": \"rx\",\n  \"frequency\": {freq},\n  \"stub\": true\n}}"
                ));
            }
            let port = usb_port(home)?;
            let reply = cli_interrupt(
                &port,
                &format!("subghz rx {freq} 0"),
                Duration::from_secs(4),
            )?;
            Ok(format!(
                "{{\n  \"mode\": \"rx\",\n  \"frequency\": {freq},\n  \"reply\": {}\n}}",
                json_str(reply.trim())
            ))
        }
        "tx" => {
            let path = flipper_path(
                text.ok_or_else(|| "subghz tx needs a Flipper file path".to_string())?,
            )?;
            if stub_enabled(home) {
                return Ok(format!(
                    "{{\n  \"mode\": \"tx\",\n  \"path\": {},\n  \"stub\": true\n}}",
                    json_str(&path)
                ));
            }
            let port = usb_port(home)?;
            let reply = cli(
                &port,
                &format!("subghz tx_from_file {path} 1 0"),
                Duration::from_secs(6),
            )?;
            Ok(format!(
                "{{\n  \"mode\": \"tx\",\n  \"path\": {},\n  \"reply\": {}\n}}",
                json_str(&path),
                json_str(reply.trim())
            ))
        }
        _ => Err("subghz target must be rx or tx".into()),
    }
}

pub fn hid(home: &Home, text: Option<&str>) -> Result<String, String> {
    let payload = hid_text(text.ok_or_else(|| "hid text is required".to_string())?)?;
    if stub_enabled(home) {
        return Ok(format!(
            "{{\n  \"typed\": {},\n  \"stub\": true\n}}",
            json_str(&payload)
        ));
    }
    let devices = discover(home);
    if devices.iter().all(|device| !device.linked) {
        return Err("no Flipper is attached".into());
    }
    Ok(format!(
        "{{\n  \"typed\": {},\n  \"sent\": false,\n  \"note\": \"Flipper USB CLI is open. Switch the Flipper to USB HID, then ask again.\"\n}}",
        json_str(&payload)
    ))
}

pub fn console(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    let mode = target.unwrap_or("read").trim().to_ascii_lowercase();
    let mut state = load_console(home);
    match mode.as_str() {
        "show" => {
            let prompt = text.unwrap_or("").trim();
            if prompt.is_empty() {
                return Err("console text is required".into());
            }
            if prompt.len() > 200 {
                return Err("console text is too long".into());
            }
            state.prompt = prompt.to_string();
            if stub_enabled(home) {
                state.reply = format!("stub heard: {prompt}");
            } else if let Ok(port) = usb_port(home) {
                let _ = cli(&port, "input dump", Duration::from_secs(2));
                state.reply = "shown on host; Flipper buttons can answer".to_string();
            } else {
                state.reply = "no Flipper USB link; host console kept the prompt".into();
            }
            save_console(home, &state)?;
        }
        "press" => {
            let button = text.unwrap_or("").trim().to_ascii_lowercase();
            if !BUTTONS.contains(&button.as_str()) {
                return Err("console button must be up, down, left, right, back, or ok".into());
            }
            if !stub_enabled(home) {
                if let Ok(port) = usb_port(home) {
                    let _ = cli(
                        &port,
                        &format!("input send {button} press"),
                        Duration::from_secs(2),
                    );
                    let _ = cli(
                        &port,
                        &format!("input send {button} short"),
                        Duration::from_secs(2),
                    );
                    let _ = cli(
                        &port,
                        &format!("input send {button} release"),
                        Duration::from_secs(2),
                    );
                }
            }
            state.reply = format!("button {button}");
            save_console(home, &state)?;
        }
        "read" => {}
        _ => return Err("console target must be show, press, or read".into()),
    }
    serde_json::to_string_pretty(&state).map_err(|err| err.to_string())
}

pub fn flipper_path(raw: &str) -> Result<String, String> {
    let path = raw.trim();
    if !(path.starts_with("/ext") || path.starts_with("/int")) {
        return Err("Flipper path must start with /ext or /int".into());
    }
    if path.contains("..") || path.contains('\\') || path.contains('\0') {
        return Err("Flipper path is invalid".into());
    }
    if !path
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '/' | '.' | '_' | '-'))
    {
        return Err("Flipper path is invalid".into());
    }
    Ok(path.to_string())
}

pub fn gpio_pin(raw: Option<&str>) -> Result<String, String> {
    let pin = raw.unwrap_or("").trim().to_ascii_uppercase();
    if PINS.contains(&pin.as_str()) {
        Ok(pin)
    } else {
        Err("gpio pin must be PA7, PA6, PA4, PB3, PB2, PC3, PC1, or PC0".into())
    }
}

pub fn hid_text(raw: &str) -> Result<String, String> {
    let text = raw.trim();
    if text.is_empty() {
        return Err("hid text is required".into());
    }
    if text.len() > 120 {
        return Err("hid text is too long".into());
    }
    if !text.chars().all(|ch| {
        ch.is_ascii_alphanumeric() || matches!(ch, ' ' | '.' | ',' | '-' | '_' | '@' | '/' | ':')
    }) {
        return Err("hid text has an invalid character".into());
    }
    Ok(text.to_string())
}

fn stub_enabled(home: &Home) -> bool {
    std::env::var("USELESS_FLIPPER_STUB").ok().as_deref() == Some("1")
        || home.root.join("flipper.stub").exists()
}

fn stub_status() -> String {
    "{\n  \"port\": \"stub\",\n  \"device\": \"Flipper Zero stub\",\n  \"power\": \"battery 100\",\n  \"bluetooth\": \"ready\",\n  \"stub\": true\n}".into()
}

fn discover(home: &Home) -> Vec<FlipperDevice> {
    if stub_enabled(home) {
        return vec![
            FlipperDevice {
                name: "Flipper Zero stub".into(),
                transport: "usb".into(),
                port: Some("stub".into()),
                linked: true,
            },
            FlipperDevice {
                name: "Flipper Zero stub".into(),
                transport: "bluetooth".into(),
                port: None,
                linked: true,
            },
        ];
    }
    let mut devices = Vec::new();
    for port in usb_ports() {
        devices.push(FlipperDevice {
            name: "Flipper Zero".into(),
            transport: "usb".into(),
            port: Some(port),
            linked: true,
        });
    }
    for name in bluetooth_names() {
        devices.push(FlipperDevice {
            name,
            transport: "bluetooth".into(),
            port: None,
            linked: false,
        });
    }
    devices
}

fn usb_port(home: &Home) -> Result<String, String> {
    if let Ok(port) = std::env::var("USELESS_FLIPPER_PORT") {
        if !port.trim().is_empty() {
            return Ok(port);
        }
    }
    let _ = home;
    usb_ports()
        .into_iter()
        .next()
        .ok_or_else(|| "no Flipper USB serial port is attached".into())
}

fn usb_ports() -> Vec<String> {
    let mut ports = Vec::new();
    if let Ok(entries) = fs::read_dir("/dev/serial/by-id") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if is_usb_flipper_name(&name) {
                if let Ok(target) = fs::canonicalize(entry.path()) {
                    ports.push(target.to_string_lossy().into_owned());
                }
            }
        }
    }
    let Ok(entries) = fs::read_dir("/dev") else {
        ports.sort();
        ports.dedup();
        return ports;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        if is_usb_flipper_name(&name) {
            ports.push(path.to_string_lossy().into_owned());
        }
    }
    ports.sort();
    ports.dedup();
    ports
}

fn is_usb_flipper_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("flip_")
        || lower.contains("flipper")
        || lower.starts_with("cu.usbmodemflip")
        || lower.contains("usbmodemflip")
}

fn bluetooth_names() -> Vec<String> {
    let output = if cfg!(target_os = "macos") {
        Command::new("system_profiler")
            .arg("SPBluetoothDataType")
            .output()
    } else {
        Command::new("bluetoothctl").arg("devices").output()
    };
    let Ok(output) = output else {
        return Vec::new();
    };
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| line.to_ascii_lowercase().contains("flipper"))
        .map(|line| line.trim().trim_end_matches(':').to_string())
        .filter(|line| !line.is_empty())
        .collect()
}

fn cli(port: &str, command: &str, timeout: Duration) -> Result<String, String> {
    let mut file = open_port(port)?;
    let _ = read_until_prompt(&mut file, Duration::from_secs(2));
    file.write_all(format!("{command}\r\n").as_bytes())
        .map_err(|err| err.to_string())?;
    read_until_prompt(&mut file, timeout)
}

fn cli_interrupt(port: &str, command: &str, timeout: Duration) -> Result<String, String> {
    let mut file = open_port(port)?;
    let _ = read_until_prompt(&mut file, Duration::from_secs(2));
    file.write_all(format!("{command}\r\n").as_bytes())
        .map_err(|err| err.to_string())?;
    let mut captured = read_for(&mut file, timeout);
    file.write_all(&[0x03]).map_err(|err| err.to_string())?;
    captured.push_str(&read_until_prompt(&mut file, Duration::from_secs(2)).unwrap_or_default());
    Ok(captured)
}

fn open_port(port: &str) -> Result<fs::File, String> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(port)
        .map_err(|err| format!("cannot open Flipper port {port}: {err}"))?;
    configure_port(&file)?;
    set_nonblocking(&file)?;
    Ok(file)
}

fn set_nonblocking(file: &fs::File) -> Result<(), String> {
    use std::os::unix::io::AsRawFd;
    let fd = file.as_raw_fd();
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        if flags < 0 || libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) < 0 {
            return Err("cannot set Flipper serial to nonblocking".into());
        }
    }
    Ok(())
}

fn configure_port(file: &fs::File) -> Result<(), String> {
    use std::os::unix::io::AsRawFd;
    let fd = file.as_raw_fd();
    unsafe {
        let mut tio = std::mem::zeroed::<libc::termios>();
        if libc::tcgetattr(fd, &mut tio) != 0 {
            return Err("cannot read Flipper serial settings".into());
        }
        libc::cfmakeraw(&mut tio);
        libc::cfsetspeed(&mut tio, libc::B230400);
        tio.c_cflag |= libc::CLOCAL | libc::CREAD;
        if libc::tcsetattr(fd, libc::TCSANOW, &tio) != 0 {
            return Err("cannot set Flipper serial settings".into());
        }
    }
    Ok(())
}

fn read_until_prompt(file: &mut fs::File, timeout: Duration) -> Result<String, String> {
    let started = Instant::now();
    let mut buf = Vec::new();
    let mut byte = [0_u8; 1];
    while started.elapsed() < timeout {
        match file.read(&mut byte) {
            Ok(0) => break,
            Ok(_) => {
                buf.push(byte[0]);
                if buf.ends_with(b">: ") || buf.ends_with(b">:") {
                    break;
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(err) => return Err(err.to_string()),
        }
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn read_for(file: &mut fs::File, timeout: Duration) -> String {
    let started = Instant::now();
    let mut buf = Vec::new();
    let mut chunk = [0_u8; 128];
    while started.elapsed() < timeout {
        match file.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
    String::from_utf8_lossy(&buf).into_owned()
}

fn ir_tx_command(payload: &str) -> Result<String, String> {
    let parts: Vec<&str> = payload.split_whitespace().collect();
    if parts.len() == 2 && IR_REMOTES.contains(&parts[0]) && safe_token(parts[1]) {
        return Ok(format!("ir universal {} {}", parts[0], parts[1]));
    }
    if parts.len() == 3 && IR_PROTOCOLS.contains(&parts[0]) && is_hex(parts[1]) && is_hex(parts[2])
    {
        return Ok(format!("ir tx {} {} {}", parts[0], parts[1], parts[2]));
    }
    Err("ir tx text must be '<protocol> <address-hex> <command-hex>' or '<tv|audio|ac|projector> <signal>'".into())
}

fn subghz_freq(raw: &str) -> Result<u64, String> {
    let freq = raw
        .trim()
        .parse::<u64>()
        .map_err(|_| "subghz frequency is invalid".to_string())?;
    let allowed = (299_999_755..=348_000_000).contains(&freq)
        || (386_999_938..=464_000_000).contains(&freq)
        || (778_999_847..=928_000_000).contains(&freq);
    if allowed {
        Ok(freq)
    } else {
        Err("subghz frequency is outside the Flipper range".into())
    }
}

fn load_console(home: &Home) -> ConsoleState {
    let path = console_path(home);
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or(ConsoleState {
            prompt: String::new(),
            reply: String::new(),
        })
}

fn save_console(home: &Home, state: &ConsoleState) -> Result<(), String> {
    let path = console_path(home);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    fs::write(path, serde_json::to_vec_pretty(state).unwrap()).map_err(|err| err.to_string())
}

fn console_path(home: &Home) -> PathBuf {
    home.root.join("mind").join("flipper-console.json")
}

fn json_str(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".into())
}

fn safe_token(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'))
}

fn is_hex(value: &str) -> bool {
    !value.is_empty() && value.chars().all(|ch| ch.is_ascii_hexdigit())
}

#[allow(dead_code)]
fn _path_exists(path: &Path) -> bool {
    path.exists()
}

#[cfg(test)]
mod tests {
    use super::{flipper_path, gpio_pin, hid_text, ir_tx_command, subghz_freq};

    #[test]
    fn rejects_escaping_flipper_paths() {
        assert!(flipper_path("/ext/nfc/card.nfc").is_ok());
        assert!(flipper_path("/tmp/card.nfc").is_err());
        assert!(flipper_path("/ext/../int/secret").is_err());
    }

    #[test]
    fn accepts_only_known_gpio_pins() {
        assert_eq!(gpio_pin(Some("pa7")).unwrap(), "PA7");
        assert!(gpio_pin(Some("PD0")).is_err());
    }

    #[test]
    fn rejects_unsafe_hid_and_radio_input() {
        assert!(hid_text("hello flipper").is_ok());
        assert!(hid_text("hello; reboot").is_err());
        assert!(ir_tx_command("NEC 00 01").is_ok());
        assert!(ir_tx_command("NEC 00;id 01").is_err());
        assert!(subghz_freq("433920000").is_ok());
        assert!(subghz_freq("1000").is_err());
    }
}
