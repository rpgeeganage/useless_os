use crate::state::Home;
use std::fs;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

static SUPERVISOR: Mutex<Supervisor> = Mutex::new(Supervisor {
    child: None,
    attempts: 0,
    failed_probes: 0,
});

struct Supervisor {
    child: Option<Child>,
    attempts: u32,
    failed_probes: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Starting,
    Ready,
    Degraded,
    Stub,
    Unavailable,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Starting => "Starting",
            Status::Ready => "Ready",
            Status::Degraded => "Degraded",
            Status::Stub => "Stub",
            Status::Unavailable => "Unavailable",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw.trim() {
            "Ready" => Status::Ready,
            "Degraded" => Status::Degraded,
            "Stub" => Status::Stub,
            "Unavailable" => Status::Unavailable,
            _ => Status::Starting,
        }
    }
}

pub fn state_path(home: &Home) -> std::path::PathBuf {
    home.mind_dir().join("model.state")
}

fn status_lock_path(home: &Home) -> std::path::PathBuf {
    home.mind_dir().join("model.state.lock")
}

struct StatusGuard {
    file: fs::File,
}

impl Drop for StatusGuard {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;
            unsafe {
                libc::flock(self.file.as_raw_fd(), libc::LOCK_UN);
            }
        }
    }
}

fn lock_status(home: &Home) -> Option<StatusGuard> {
    let _ = home.ensure_layout();
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(status_lock_path(home))
        .ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::io::AsRawFd;
        unsafe {
            libc::flock(file.as_raw_fd(), libc::LOCK_EX);
        }
    }
    Some(StatusGuard { file })
}

fn write_status_unlocked(home: &Home, status: Status, reason: &str) {
    let body = if reason.trim().is_empty() {
        format!("{}\n", status.as_str())
    } else {
        format!("{}\n{}\n", status.as_str(), reason.trim())
    };
    let _ = crate::state::write_private(&state_path(home), &body);
}

fn read_status_unlocked(home: &Home) -> Status {
    fs::read_to_string(state_path(home))
        .ok()
        .and_then(|raw| raw.lines().next().map(Status::parse))
        .unwrap_or(Status::Starting)
}

pub fn write_status(home: &Home, status: Status, reason: &str) {
    let _guard = lock_status(home);
    write_status_unlocked(home, status, reason);
}

pub fn read_status(home: &Home) -> Status {
    let _guard = lock_status(home);
    read_status_unlocked(home)
}

pub fn reason(home: &Home) -> String {
    fs::read_to_string(state_path(home))
        .ok()
        .and_then(|raw| raw.lines().nth(1).map(|line| line.to_string()))
        .unwrap_or_default()
}

pub fn usable(home: &Home) -> bool {
    match read_status(home) {
        Status::Stub => true,
        Status::Ready => probe_ok(home),
        Status::Unavailable => false,
        _ => false,
    }
}

pub fn mark_start(home: &Home, driver: &str) {
    let _guard = lock_status(home);
    if driver == "stub" {
        write_status_unlocked(home, Status::Stub, "stub driver");
    } else if driver == "none" {
        write_status_unlocked(home, Status::Unavailable, "inference_unavailable");
    } else {
        write_status_unlocked(home, Status::Starting, "");
    }
}

pub fn after_start(home: &Home, driver: &str, result: Result<(), String>) {
    let _guard = lock_status(home);
    match (driver, result) {
        ("stub", _) => {
            if read_status_unlocked(home) != Status::Degraded {
                write_status_unlocked(home, Status::Stub, "stub driver");
            }
        }
        ("none", _) => {
            if crate::provider::load(home).mode == "remote" {
                match remote_ready(home) {
                    Ok(()) => write_status_unlocked(home, Status::Ready, "remote provider"),
                    Err(reason) => write_status_unlocked(home, Status::Unavailable, &reason),
                }
            } else {
                write_status_unlocked(home, Status::Unavailable, "inference_unavailable");
            }
        }
        ("openai", Ok(())) => match remote_ready(home) {
            Ok(()) => write_status_unlocked(home, Status::Ready, "remote provider"),
            Err(reason) => write_status_unlocked(home, Status::Degraded, &reason),
        },
        (_, Ok(())) if probe_ok(home) => write_status_unlocked(home, Status::Ready, ""),
        (_, Ok(())) => write_status_unlocked(home, Status::Degraded, "model health check failed"),
        (_, Err(err)) => write_status_unlocked(home, Status::Degraded, &err),
    }
}

pub fn refresh_from_provider(home: &Home) {
    let Ok(bundle) = crate::bundle::load_unsigned(&home.vault_dir()) else {
        return;
    };
    match crate::provider::active_mode(home, &bundle).as_str() {
        "remote" => match crate::provider::remote_ready(home, &bundle) {
            Ok(()) => write_status(home, Status::Ready, "remote provider"),
            Err(reason) => write_status(home, Status::Unavailable, &reason),
        },
        "core" => write_status(home, Status::Unavailable, "inference_unavailable"),
        "stub" => write_status(home, Status::Stub, "stub driver"),
        _ => {}
    }
}

pub fn probe_ok(home: &Home) -> bool {
    if let Some(raw) = home.fault_text("model.probe") {
        return raw == "ok";
    }
    if let Ok(raw) = std::env::var("USELESS_MODEL_PROBE") {
        return raw == "ok";
    }
    if read_status_unlocked(home) == Status::Stub {
        return true;
    }
    if remote_ready(home).is_ok() {
        return true;
    }
    let Ok(url) = fs::read_to_string(home.llama_url_path()) else {
        return false;
    };
    crate::llm::llama_health(url.trim())
}

fn remote_ready(home: &Home) -> Result<(), String> {
    let bundle = crate::bundle::load_unsigned(&home.vault_dir()).map_err(|err| err.to_string())?;
    crate::provider::remote_ready(home, &bundle)
}

pub fn wait_ready(home: &Home, timeout: Duration) -> Result<Status, String> {
    let start = std::time::Instant::now();
    loop {
        let status = read_status(home);
        match status {
            Status::Stub => return Ok(status),
            Status::Unavailable => return Ok(status),
            Status::Ready => {
                if probe_ok(home) {
                    return Ok(status);
                }
                write_status(home, Status::Degraded, "model health check failed");
                return Err("model health check failed".into());
            }
            Status::Degraded => {
                let reason = reason(home);
                if reason.is_empty() {
                    return Err("the local model is degraded".into());
                }
                return Err(reason);
            }
            Status::Starting => {}
        }
        if start.elapsed() >= timeout {
            return Err("the local model is still starting".into());
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}

pub fn spawn_owned(home: &Home, runtime: &crate::runtime::Runtime) -> Result<(), String> {
    let mut guard = SUPERVISOR.lock().map_err(|err| err.to_string())?;
    if guard
        .child
        .as_mut()
        .and_then(|child| child.try_wait().ok().flatten())
        .is_none()
        && guard.child.is_some()
    {
        return Ok(());
    }
    if home.fault("fake.model") || std::env::var("USELESS_FAKE_MODEL").ok().as_deref() == Some("1")
    {
        let child = Command::new("sleep")
            .arg("30")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| err.to_string())?;
        guard.child = Some(child);
        write_status(home, Status::Ready, "fake model");
        return Ok(());
    }
    match crate::llm::start_resident_model(runtime) {
        Ok(child) => {
            guard.child = child;
            Ok(())
        }
        Err(err) => Err(err.to_string()),
    }
}

pub fn child_count() -> usize {
    SUPERVISOR
        .lock()
        .ok()
        .map(|guard| usize::from(guard.child.is_some()))
        .unwrap_or(0)
}

pub fn note_probe_failure(home: &Home) -> u32 {
    let mut guard = SUPERVISOR.lock().unwrap_or_else(|err| err.into_inner());
    guard.failed_probes += 1;
    if guard.failed_probes >= 3 {
        let _ = restart_locked(home, &mut guard);
    }
    guard.failed_probes
}

pub fn supervise(home: &Home) {
    note_child_exit(home);
    if read_status(home) == Status::Ready && !probe_ok(home) {
        note_probe_failure(home);
        if !probe_ok(home) {
            write_status(home, Status::Degraded, "model health check failed");
        }
    }
}

pub fn note_child_exit(home: &Home) {
    let mut guard = SUPERVISOR.lock().unwrap_or_else(|err| err.into_inner());
    let exited = guard
        .child
        .as_mut()
        .and_then(|child| child.try_wait().ok().flatten())
        .is_some();
    if exited {
        guard.child = None;
        let _ = restart_locked(home, &mut guard);
    }
}

fn restart_locked(home: &Home, guard: &mut Supervisor) -> Result<(), String> {
    if guard.attempts >= 3 {
        write_status(home, Status::Degraded, "model restart limit reached");
        return Err("model restart limit reached".into());
    }
    let delay = match guard.attempts {
        0 => 1,
        1 => 5,
        _ => 30,
    };
    let delay = home
        .fault_text("restart.delay")
        .and_then(|raw| raw.parse::<u64>().ok())
        .or_else(|| {
            std::env::var("USELESS_RESTART_DELAY_MS")
                .ok()
                .and_then(|raw| raw.parse::<u64>().ok())
        })
        .unwrap_or(delay * 1000);
    std::thread::sleep(Duration::from_millis(delay));
    if let Some(mut child) = guard.child.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
    guard.attempts += 1;
    guard.failed_probes = 0;
    write_status(home, Status::Starting, "restarting resident model");
    let _ = crate::events::notice(home, "model", "resident", "resident model restarting");
    if home.fault("fake.model") || std::env::var("USELESS_FAKE_MODEL").ok().as_deref() == Some("1")
    {
        let child = Command::new("sleep")
            .arg("30")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| err.to_string())?;
        guard.child = Some(child);
        write_status(home, Status::Ready, "fake model recovered");
        let _ = crate::events::notice(home, "model", "resident", "resident model recovered");
        return Ok(());
    }
    write_status(
        home,
        Status::Degraded,
        "resident model needs a live restart",
    );
    Ok(())
}

pub fn shutdown(home: &Home) {
    let mut guard = SUPERVISOR.lock().unwrap_or_else(|err| err.into_inner());
    if let Some(mut child) = guard.child.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let _ = fs::remove_file(home.llama_pid_path());
    let _ = fs::remove_file(home.llama_url_path());
}

pub fn attempts() -> u32 {
    SUPERVISOR
        .lock()
        .ok()
        .map(|guard| guard.attempts)
        .unwrap_or(0)
}

pub fn reset_for_test() {
    shutdown_children();
    if let Ok(mut guard) = SUPERVISOR.lock() {
        guard.attempts = 0;
        guard.failed_probes = 0;
    }
}

fn shutdown_children() {
    if let Ok(mut guard) = SUPERVISOR.lock() {
        if let Some(mut child) = guard.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
