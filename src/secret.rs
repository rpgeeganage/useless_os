use crate::state::Home;
use serde_json::json;
use std::fs;
use std::io::{self, BufRead, IsTerminal, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(180);

static SURFACE: AtomicBool = AtomicBool::new(false);

pub fn use_surface() {
    SURFACE.store(true, Ordering::SeqCst);
}

pub fn surface_mode() -> bool {
    SURFACE.load(Ordering::SeqCst)
}

pub fn clear_surface() {
    SURFACE.store(false, Ordering::SeqCst);
}

pub fn pending_path(home: &Home) -> std::path::PathBuf {
    home.mind_dir().join("secret.pending")
}

pub fn reply_path(home: &Home) -> std::path::PathBuf {
    home.mind_dir().join("secret.reply")
}

pub fn pending(home: &Home) -> Option<String> {
    fs::read_to_string(pending_path(home))
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

pub fn label(target: &str) -> &'static str {
    match target {
        "wifi" => "Wi-Fi passphrase",
        "smtp" => "SMTP password",
        "vault" => "vault passphrase",
        "auth" => "caller passphrase",
        _ => "frontier key",
    }
}

pub fn wait(home: &Home, target: &str) -> Result<String, String> {
    let _ = home.ensure_layout();
    let _ = fs::remove_file(reply_path(home));
    fs::write(pending_path(home), format!("{target}\n")).map_err(|err| err.to_string())?;
    let start = Instant::now();
    loop {
        if let Ok(value) = fs::read_to_string(reply_path(home)) {
            let _ = fs::remove_file(reply_path(home));
            let _ = fs::remove_file(pending_path(home));
            if value.trim().is_empty() {
                return Err("secret is required".into());
            }
            return Ok(value);
        }
        if start.elapsed() > WAIT {
            let _ = fs::remove_file(pending_path(home));
            let _ = fs::remove_file(reply_path(home));
            return Err("secret was not provided".into());
        }
        thread::sleep(Duration::from_millis(40));
    }
}

pub fn provide(home: &Home, value: &str) -> Result<String, String> {
    if pending(home).is_none() {
        return Err("no secret is waiting".into());
    }
    if value.trim().is_empty() {
        return Err("secret is required".into());
    }
    crate::state::write_private(&reply_path(home), value.trim()).map_err(|err| err.to_string())?;
    Ok("secret received".into())
}

pub fn store_remote(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    if home.guest.is_some() {
        return Err("a guest cannot store a secret".into());
    }
    if !crate::caller::remote_body() {
        return Err("secret.store is for a remote agent. Chat uses secret.ask.".into());
    }
    let name = target.unwrap_or("").trim();
    let value = text.unwrap_or("").trim();
    if value.is_empty() {
        return Err("secret is required".into());
    }
    fs::create_dir_all(home.secrets_dir()).map_err(|err| err.to_string())?;
    match name {
        "wifi" => {
            crate::state::write_private(&home.secrets_dir().join("wifi.key"), value)
                .map_err(|err| err.to_string())?;
            Ok("wifi passphrase stored".into())
        }
        "smtp" => {
            crate::state::write_private(&home.secrets_dir().join("smtp.pass"), value)
                .map_err(|err| err.to_string())?;
            Ok("smtp password stored".into())
        }
        _ => Err("secret.store accepts wifi or smtp".into()),
    }
}

pub fn stored(home: &Home, name: &str) -> bool {
    let path = match name {
        "frontier" => home.frontier_key_path(),
        "wifi" => home.secrets_dir().join("wifi.key"),
        "vault" => home.secrets_dir().join("vault.key"),
        "auth" => home.secrets_dir().join("auth.pass"),
        "smtp" => home.secrets_dir().join("smtp.pass"),
        _ => return false,
    };
    fs::read_to_string(path)
        .map(|value| !value.trim().is_empty())
        .unwrap_or(false)
}

pub fn status(home: &Home) -> Result<String, String> {
    serde_json::to_string_pretty(&json!({
        "frontier": stored(home, "frontier"),
        "wifi": stored(home, "wifi"),
        "vault": stored(home, "vault"),
        "auth": stored(home, "auth"),
        "smtp": stored(home, "smtp"),
        "pending": pending(home),
    }))
    .map_err(|err| err.to_string())
}

pub fn capture_line(hidden: bool) -> Result<String, String> {
    if hidden && io::stdin().is_terminal() {
        let mut stdout = io::stdout();
        write!(stdout, "Paste the secret. It stays with the body.\nSecret: ")
            .map_err(|err| err.to_string())?;
        stdout.flush().map_err(|err| err.to_string())?;
        let value = read_hidden_line()?;
        writeln!(stdout).map_err(|err| err.to_string())?;
        return Ok(value);
    }
    let mut line = String::new();
    io::stdin()
        .lock()
        .read_line(&mut line)
        .map_err(|err| err.to_string())?;
    Ok(line)
}

pub fn cancel(home: &Home) {
    let _ = crate::state::write_private(&reply_path(home), "\n");
}

pub fn serve_pending(home: &Home) -> Result<bool, String> {
    let Some(target) = pending(home) else {
        return Ok(false);
    };
    println!("The body needs the {}.", label(&target));
    let value = capture_line(true)?;
    provide(home, &value)?;
    Ok(true)
}

pub fn run_turn<T, E>(
    home: &Home,
    work: impl FnOnce() -> Result<T, E> + Send + 'static,
    map_err: impl Fn(String) -> E,
) -> Result<T, E>
where
    T: Send + 'static,
    E: Send + 'static,
{
    let handle = thread::spawn(work);
    while !handle.is_finished() {
        if pending(home).is_some() {
            if let Err(err) = serve_pending(home) {
                cancel(home);
                return Err(map_err(err));
            }
        }
        thread::sleep(Duration::from_millis(40));
    }
    handle
        .join()
        .unwrap_or_else(|_| Err(map_err("the mind turn failed".into())))
}

fn read_hidden_line() -> Result<String, String> {
    use std::os::unix::io::AsRawFd;
    let fd = io::stdin().as_raw_fd();
    let mut term = unsafe { std::mem::zeroed::<libc::termios>() };
    if unsafe { libc::tcgetattr(fd, &mut term) } != 0 {
        return Err("could not hide secret input".into());
    }
    let original = term;
    term.c_lflag &= !libc::ECHO;
    term.c_lflag |= libc::ICANON;
    if unsafe { libc::tcsetattr(fd, libc::TCSANOW, &term) } != 0 {
        return Err("could not hide secret input".into());
    }
    let mut line = String::new();
    let read = io::stdin().lock().read_line(&mut line);
    unsafe {
        libc::tcsetattr(fd, libc::TCSANOW, &original);
    }
    read.map_err(|err| err.to_string())?;
    Ok(line)
}
