use serde::Serialize;
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Serialize)]
pub struct TimeStatus {
    pub unix: u64,
    pub utc: String,
}

#[derive(Serialize)]
pub struct HealthStatus {
    pub health: String,
    pub hostname: String,
    pub os: String,
    pub uptime_seconds: Option<u64>,
    pub load: Option<[f64; 3]>,
    pub cpu_count: Option<usize>,
    pub memory_total_kb: Option<u64>,
    pub memory_available_kb: Option<u64>,
}

#[derive(Serialize)]
pub struct DiskStatus {
    pub filesystem_total_bytes: u64,
    pub filesystem_free_bytes: u64,
    pub workspace_used_bytes: u64,
    pub path: String,
    pub path_used_bytes: u64,
}

#[derive(Serialize)]
pub struct NetStatus {
    pub hostname: String,
    pub default_route: bool,
    pub interfaces: Vec<NetInterface>,
}

#[derive(Serialize)]
pub struct NetInterface {
    pub name: String,
    pub state: String,
}

#[derive(Serialize)]
pub struct FileStat {
    pub path: String,
    pub kind: String,
    pub bytes: u64,
    pub modified_unix: Option<u64>,
}

pub fn time_status() -> TimeStatus {
    let unix = now_unix();
    TimeStatus {
        unix,
        utc: unix_to_utc(unix as i64),
    }
}

pub fn health_status() -> HealthStatus {
    let memory = memory_kb();
    HealthStatus {
        health: "ok".into(),
        hostname: hostname(),
        os: os_name(),
        uptime_seconds: uptime_seconds(),
        load: load_average(),
        cpu_count: cpu_count(),
        memory_total_kb: memory.0,
        memory_available_kb: memory.1,
    }
}

pub fn disk_status(workspace: &Path, path: &Path, relative: &str) -> Result<DiskStatus, String> {
    let (total, free) = filesystem_bytes(workspace)?;
    Ok(DiskStatus {
        filesystem_total_bytes: total,
        filesystem_free_bytes: free,
        workspace_used_bytes: used_bytes(workspace)?,
        path: relative.into(),
        path_used_bytes: used_bytes(path)?,
    })
}

pub fn net_status() -> NetStatus {
    NetStatus {
        hostname: hostname(),
        default_route: default_route_present(),
        interfaces: interfaces(),
    }
}

#[derive(Serialize)]
pub struct ProcessInfo {
    pub pid: u32,
    pub name: String,
}

#[derive(Serialize)]
pub struct ServiceInfo {
    pub name: String,
    pub state: String,
}

#[derive(Serialize)]
pub struct ConnectionInfo {
    pub local: String,
    pub remote: String,
    pub state: String,
}

#[derive(Serialize)]
pub struct UserInfo {
    pub name: String,
    pub uid: u32,
}

pub fn process_list() -> Vec<ProcessInfo> {
    let mut items = Vec::new();
    #[cfg(target_os = "linux")]
    {
        if let Ok(entries) = fs::read_dir("/proc") {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let Some(pid) = name.to_str().and_then(|value| value.parse::<u32>().ok()) else {
                    continue;
                };
                let comm = fs::read_to_string(entry.path().join("comm"))
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                if !comm.is_empty() {
                    items.push(ProcessInfo { pid, name: comm });
                }
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        if let Ok(output) = std::process::Command::new("ps")
            .args(["-axo", "pid=,comm="])
            .output()
        {
            for line in String::from_utf8_lossy(&output.stdout).lines() {
                let line = line.trim();
                let mut parts = line.split_whitespace();
                let Some(pid) = parts.next().and_then(|value| value.parse::<u32>().ok()) else {
                    continue;
                };
                let name = parts.collect::<Vec<_>>().join(" ");
                if !name.is_empty() {
                    items.push(ProcessInfo { pid, name });
                }
            }
        }
    }
    items.sort_by_key(|item| item.pid);
    items.truncate(80);
    items
}

pub fn service_list() -> Vec<ServiceInfo> {
    #[cfg(target_os = "linux")]
    {
        let output = std::process::Command::new("systemctl")
            .args([
                "list-units",
                "--type=service",
                "--all",
                "--no-pager",
                "--plain",
                "--no-legend",
            ])
            .output();
        let Ok(output) = output else {
            return Vec::new();
        };
        let mut items = Vec::new();
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            let mut parts = line.split_whitespace();
            let Some(name) = parts.next() else { continue };
            let state = parts.nth(2).unwrap_or("unknown").to_string();
            items.push(ServiceInfo {
                name: name.to_string(),
                state,
            });
        }
        items.truncate(80);
        items
    }
    #[cfg(not(target_os = "linux"))]
    {
        Vec::new()
    }
}

pub fn service_status(name: &str) -> Result<ServiceInfo, String> {
    if !valid_service_name(name) {
        return Err("service name is invalid".into());
    }
    #[cfg(target_os = "linux")]
    {
        let output = std::process::Command::new("systemctl")
            .args(["is-active", name])
            .output()
            .map_err(|err| err.to_string())?;
        let state = String::from_utf8_lossy(&output.stdout).trim().to_string();
        Ok(ServiceInfo {
            name: name.into(),
            state: if state.is_empty() {
                "unknown".into()
            } else {
                state
            },
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        Ok(ServiceInfo {
            name: name.into(),
            state: "unavailable".into(),
        })
    }
}

pub fn connections() -> Vec<ConnectionInfo> {
    #[cfg(target_os = "linux")]
    {
        let mut items = parse_proc_net("/proc/net/tcp");
        items.extend(parse_proc_net("/proc/net/tcp6"));
        items.truncate(80);
        items
    }
    #[cfg(not(target_os = "linux"))]
    {
        Vec::new()
    }
}

pub fn user_list() -> Vec<UserInfo> {
    let raw = fs::read_to_string("/etc/passwd").unwrap_or_default();
    let mut items = Vec::new();
    for line in raw.lines() {
        let mut parts = line.split(':');
        let Some(name) = parts.next() else { continue };
        let _ = parts.next();
        let Some(uid) = parts.next().and_then(|value| value.parse::<u32>().ok()) else {
            continue;
        };
        items.push(UserInfo {
            name: name.into(),
            uid,
        });
    }
    items
}

pub fn machine_log(count: usize) -> String {
    let count = count.clamp(1, 50);
    #[cfg(target_os = "linux")]
    {
        let output = std::process::Command::new("journalctl")
            .args(["-n", &count.to_string(), "--no-pager", "-o", "short"])
            .output();
        if let Ok(output) = output {
            let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !text.is_empty() {
                return text;
            }
        }
        if let Ok(raw) = fs::read_to_string("/var/log/syslog") {
            let lines: Vec<&str> = raw.lines().collect();
            let start = lines.len().saturating_sub(count);
            return lines[start..].join("\n");
        }
        "(none)".into()
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = count;
        "machine log is available on the Debian image".into()
    }
}

fn valid_service_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '@' | '-'))
}

#[cfg(target_os = "linux")]
fn parse_proc_net(path: &str) -> Vec<ConnectionInfo> {
    let raw = fs::read_to_string(path).unwrap_or_default();
    let mut items = Vec::new();
    for line in raw.lines().skip(1) {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 4 {
            continue;
        }
        items.push(ConnectionInfo {
            local: parts[1].into(),
            remote: parts[2].into(),
            state: parts[3].into(),
        });
    }
    items
}

pub fn file_stat(path: &Path, relative: &str) -> Result<FileStat, String> {
    let metadata = fs::symlink_metadata(path).map_err(|err| err.to_string())?;
    if metadata.file_type().is_symlink() {
        return Err("path escapes the workspace".into());
    }
    let kind = if metadata.is_dir() {
        "folder"
    } else if metadata.is_file() {
        "file"
    } else {
        "other"
    };
    let modified_unix = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_secs());
    Ok(FileStat {
        path: relative.into(),
        kind: kind.into(),
        bytes: if metadata.is_file() {
            metadata.len()
        } else {
            used_bytes(path)?
        },
        modified_unix,
    })
}

pub fn hostname() -> String {
    let mut buf = [0u8; 256];
    let rc = unsafe { libc::gethostname(buf.as_mut_ptr() as *mut libc::c_char, buf.len()) };
    if rc != 0 {
        return "unknown".into();
    }
    let end = buf.iter().position(|byte| *byte == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).into_owned()
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn unix_to_utc(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let tod = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = tod / 3_600;
    let minute = (tod % 3_600) / 60;
    let second = tod % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    (year as i32, month as u32, day as u32)
}

fn os_name() -> String {
    if let Ok(raw) = fs::read_to_string("/etc/os-release") {
        for line in raw.lines() {
            if let Some(value) = line.strip_prefix("PRETTY_NAME=") {
                return value.trim_matches('"').to_string();
            }
        }
    }
    std::env::consts::OS.into()
}

fn uptime_seconds() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let raw = fs::read_to_string("/proc/uptime").ok()?;
        let first = raw.split_whitespace().next()?;
        first.parse::<f64>().ok().map(|value| value as u64)
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

fn load_average() -> Option<[f64; 3]> {
    let mut loads = [0.0; 3];
    let count = unsafe { libc::getloadavg(loads.as_mut_ptr(), 3) };
    if count == 3 {
        Some(loads)
    } else {
        None
    }
}

pub(crate) fn cpu_count() -> Option<usize> {
    std::thread::available_parallelism()
        .ok()
        .map(|count| count.get())
}

pub(crate) fn memory_kb() -> (Option<u64>, Option<u64>) {
    #[cfg(target_os = "linux")]
    {
        let raw = fs::read_to_string("/proc/meminfo").unwrap_or_default();
        (
            meminfo_kb(&raw, "MemTotal:"),
            meminfo_kb(&raw, "MemAvailable:"),
        )
    }
    #[cfg(target_os = "macos")]
    {
        (macos_mem_kb(), None)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        (None, None)
    }
}

#[cfg(target_os = "linux")]
fn meminfo_kb(raw: &str, key: &str) -> Option<u64> {
    raw.lines().find_map(|line| {
        let rest = line.strip_prefix(key)?;
        rest.split_whitespace().next()?.parse().ok()
    })
}

#[cfg(target_os = "macos")]
fn macos_mem_kb() -> Option<u64> {
    let mut value: u64 = 0;
    let mut size = std::mem::size_of::<u64>();
    let name = std::ffi::CString::new("hw.memsize").ok()?;
    let rc = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            &mut value as *mut u64 as *mut libc::c_void,
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc == 0 {
        Some(value / 1024)
    } else {
        None
    }
}

pub(crate) fn filesystem_bytes(path: &Path) -> Result<(u64, u64), String> {
    let c_path = std::ffi::CString::new(path.to_string_lossy().as_bytes())
        .map_err(|_| "disk path is invalid".to_string())?;
    let mut buf = unsafe { std::mem::zeroed::<libc::statvfs>() };
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut buf) };
    if rc != 0 {
        return Err("disk status is unavailable".into());
    }
    let fragment = buf.f_frsize as u64;
    Ok((
        buf.f_blocks as u64 * fragment,
        buf.f_bavail as u64 * fragment,
    ))
}

fn used_bytes(path: &Path) -> Result<u64, String> {
    let metadata = fs::symlink_metadata(path).map_err(|err| err.to_string())?;
    if metadata.file_type().is_symlink() {
        return Err("path escapes the workspace".into());
    }
    if metadata.is_file() {
        return Ok(metadata.len());
    }
    if !metadata.is_dir() {
        return Ok(0);
    }
    let mut total = 0;
    for entry in fs::read_dir(path).map_err(|err| err.to_string())? {
        let entry = entry.map_err(|err| err.to_string())?;
        total += used_bytes(&entry.path())?;
    }
    Ok(total)
}

fn default_route_present() -> bool {
    #[cfg(target_os = "linux")]
    {
        fs::read_to_string("/proc/net/route")
            .ok()
            .map(|raw| {
                raw.lines().skip(1).any(|line| {
                    line.split_whitespace()
                        .nth(1)
                        .map(|dest| dest == "00000000")
                        .unwrap_or(false)
                })
            })
            .unwrap_or(false)
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

fn interfaces() -> Vec<NetInterface> {
    #[cfg(target_os = "linux")]
    {
        let mut items = Vec::new();
        if let Ok(entries) = fs::read_dir("/sys/class/net") {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if skip_virtual_interface(&name) {
                    continue;
                }
                let state = fs::read_to_string(entry.path().join("operstate"))
                    .unwrap_or_else(|_| "unknown".into())
                    .trim()
                    .to_string();
                items.push(NetInterface { name, state });
            }
        }
        items.sort_by(|left, right| left.name.cmp(&right.name));
        items
    }
    #[cfg(not(target_os = "linux"))]
    {
        Vec::new()
    }
}

#[cfg(target_os = "linux")]
fn skip_virtual_interface(name: &str) -> bool {
    matches!(
        name,
        "bonding_masters"
            | "tunl0"
            | "gre0"
            | "gretap0"
            | "erspan0"
            | "ip_vti0"
            | "ip6_vti0"
            | "sit0"
            | "ip6tnl0"
            | "ip6gre0"
    )
}

#[cfg(test)]
mod tests {
    use super::unix_to_utc;

    #[test]
    fn unix_epoch_formats_as_utc() {
        assert_eq!(unix_to_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(unix_to_utc(1_704_067_200), "2024-01-01T00:00:00Z");
    }
}
