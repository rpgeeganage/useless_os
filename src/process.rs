use std::ffi::OsString;
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(test)]
static TEST_CURL: Mutex<Option<OsString>> = Mutex::new(None);

pub(crate) fn curl_program() -> OsString {
    #[cfg(test)]
    if let Some(path) = TEST_CURL.lock().unwrap().clone() {
        return path;
    }
    OsString::from("curl")
}

#[cfg(test)]
pub(crate) fn test_curl_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
pub(crate) fn set_test_curl(path: Option<OsString>) {
    *TEST_CURL.lock().unwrap() = path;
}

pub fn run_capped(
    command: Command,
    timeout: Duration,
    cap: usize,
    env_home: &std::path::Path,
) -> Result<String, String> {
    let timeout = fs_timeout(env_home).unwrap_or(timeout);
    run_with_input(command, timeout, cap, Stdio::null())
}

pub(crate) fn run_with_input(
    command: Command,
    timeout: Duration,
    cap: usize,
    stdin: Stdio,
) -> Result<String, String> {
    capture(command, timeout, cap, stdin, false)
}

// Job checks must compare actual stdout, including the empty string. Never
// replace it with a human diagnostic or a prefix of a larger result.
pub(crate) fn worker_output(
    command: Command,
    timeout: Duration,
    cap: usize,
    stdin: Stdio,
) -> Result<String, String> {
    capture(command, timeout, cap, stdin, true)
}

fn capture(
    mut command: Command,
    timeout: Duration,
    cap: usize,
    stdin: Stdio,
    worker: bool,
) -> Result<String, String> {
    command
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let started = Instant::now();
    let mut child = command.spawn().map_err(|err| err.to_string())?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "missing stdout".to_string())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "missing stderr".to_string())?;
    let out_buf = Arc::new(Mutex::new(Vec::new()));
    let err_buf = Arc::new(Mutex::new(Vec::new()));
    let out_clone = Arc::clone(&out_buf);
    let err_clone = Arc::clone(&err_buf);
    let out_thread = thread::spawn(move || drain(stdout, out_clone, cap));
    let err_thread = thread::spawn(move || drain(stderr, err_clone, cap));
    let status = loop {
        if started.elapsed() > timeout {
            terminate_tree(&mut child);
            return Err("command timed out".into());
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => thread::sleep(Duration::from_millis(20)),
            Err(err) => {
                terminate_tree(&mut child);
                return Err(err.to_string());
            }
        }
    };
    // A worker can exit while another process still holds the inherited
    // pipes. Keep the same deadline for draining them as for execution.
    while !out_thread.is_finished() || !err_thread.is_finished() {
        if started.elapsed() > timeout {
            terminate_tree(&mut child);
            return Err("command output timed out".into());
        }
        thread::sleep(Duration::from_millis(5));
    }
    let _ = out_thread.join();
    let _ = err_thread.join();
    let stdout = out_buf.lock().unwrap();
    if worker && status.success() {
        if stdout.len() > cap {
            return Err("worker_output_too_large".into());
        }
        return String::from_utf8(stdout.clone()).map_err(|_| "invalid_worker_utf8".into());
    }
    let mut text = String::from_utf8_lossy(&stdout).to_string();
    let err_guard = err_buf.lock().unwrap();
    let err = String::from_utf8_lossy(&err_guard);
    if !err.trim().is_empty() {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(err.trim());
    }
    text = crate::mind::clip_utf8(&text, cap, "\n[truncated]");
    if !status.success() {
        return Err(if text.trim().is_empty() {
            format!("command failed with {status}")
        } else {
            text
        });
    }
    if text.trim().is_empty() {
        Ok("command finished".into())
    } else {
        Ok(text)
    }
}

fn drain(mut reader: impl Read, buf: Arc<Mutex<Vec<u8>>>, cap: usize) {
    let mut chunk = [0_u8; 4096];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                let mut guard = buf.lock().unwrap();
                if guard.len() < cap.saturating_add(1) {
                    let room = cap.saturating_add(1).saturating_sub(guard.len());
                    guard.extend_from_slice(&chunk[..n.min(room)]);
                }
            }
            Err(_) => break,
        }
    }
}

fn terminate_tree(child: &mut Child) {
    #[cfg(unix)]
    {
        let pid = child.id() as i32;
        unsafe {
            libc::kill(-pid, libc::SIGTERM);
            libc::kill(-pid, libc::SIGKILL);
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn fs_timeout(home: &std::path::Path) -> Option<Duration> {
    let candidates = [
        home.join("child.timeout"),
        home.parent()
            .map(|parent| parent.join("child.timeout"))
            .unwrap_or_else(|| home.join("child.timeout")),
    ];
    for path in candidates {
        if let Ok(raw) = std::fs::read_to_string(path) {
            if let Ok(ms) = raw.trim().parse::<u64>() {
                return Some(Duration::from_millis(ms));
            }
        }
    }
    std::env::var("USELESS_CHILD_TIMEOUT_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .map(Duration::from_millis)
}
