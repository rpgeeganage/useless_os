use crate::owner;
use crate::runtime::Runtime;
use std::io::{self, BufRead, IsTerminal, Write};
use std::os::fd::AsRawFd;

pub fn run(runtime: &Runtime) -> Result<String, crate::runtime::RuntimeError> {
    owner::ensure(runtime)?;
    let mut stdout = io::stdout();
    let attached = crate::events::attached_names(&runtime.home);
    if crate::auth::enabled(&runtime.home) {
        write!(stdout, "Caller passphrase: ")?;
        stdout.flush()?;
        let mut pass = String::new();
        io::stdin().lock().read_line(&mut pass)?;
        if !crate::auth::check(&runtime.home, pass.trim()) {
            return Err(crate::runtime::RuntimeError::Message(
                "caller authentication failed".into(),
            ));
        }
    }
    let mode = runtime
        .current_bundle()
        .ok()
        .map(|item| crate::provider::active_mode(&runtime.home, &item))
        .unwrap_or_default();
    let hello = crate::banner::hello_with_capacity(
        crate::banner::mode_notice(&mode, crate::llm::frontier_ready(&runtime.home)),
        &attached,
        &crate::capacity::notice(&runtime.home),
    );
    writeln!(stdout, "{hello}")?;
    let seen = latest_seq(runtime);

    if io::stdin().is_terminal() {
        run_live(runtime, &mut stdout, seen)
    } else {
        run_lines(runtime, &mut stdout, seen)
    }
}

fn run_lines(
    runtime: &Runtime,
    stdout: &mut io::Stdout,
    mut seen: u64,
) -> Result<String, crate::runtime::RuntimeError> {
    let stdin = io::stdin();
    loop {
        seen = print_events(runtime, stdout, seen)?;
        write!(stdout, "> ")?;
        stdout.flush()?;
        let mut line = String::new();
        if stdin.lock().read_line(&mut line)? == 0 {
            break;
        }
        if !handle_line(runtime, stdout, line.trim())? {
            break;
        }
    }
    Ok("console closed".into())
}

fn run_live(
    runtime: &Runtime,
    stdout: &mut io::Stdout,
    mut seen: u64,
) -> Result<String, crate::runtime::RuntimeError> {
    let stdin = io::stdin();
    let fd = stdin.as_raw_fd();
    let original = set_raw(fd);
    let mut line = String::new();
    let mut pending = Vec::new();
    write!(stdout, "> ")?;
    stdout.flush()?;
    let result = loop {
        seen = match print_events_inline(runtime, stdout, seen, &line) {
            Ok(next) => next,
            Err(err) => break Err(err),
        };
        if !poll_stdin(200) {
            continue;
        }
        let mut buf = [0_u8; 1];
        let read = unsafe { libc::read(fd, buf.as_mut_ptr() as *mut _, 1) };
        if read <= 0 {
            break Ok("console closed".into());
        }
        match buf[0] {
            b'\n' | b'\r' => {
                writeln!(stdout)?;
                pending.clear();
                let text = line.trim().to_string();
                line.clear();
                match handle_line(runtime, stdout, &text) {
                    Ok(true) => {
                        write!(stdout, "> ")?;
                        stdout.flush()?;
                    }
                    Ok(false) => break Ok("console closed".into()),
                    Err(err) => break Err(err),
                }
            }
            127 | 8 => {
                pending.clear();
                if line.pop().is_some() {
                    write!(stdout, "\u{8} \u{8}")?;
                    stdout.flush()?;
                }
            }
            3 | 4 => break Ok("console closed".into()),
            byte if byte.is_ascii_control() => {}
            byte => {
                pending.push(byte);
                if let Some(text) = take_complete_utf8(&mut pending) {
                    line.push_str(&text);
                    write!(stdout, "{text}")?;
                    stdout.flush()?;
                }
            }
        }
    };
    if let Some(term) = original {
        restore(fd, term);
    }
    result
}

fn handle_line(
    runtime: &Runtime,
    stdout: &mut io::Stdout,
    line: &str,
) -> Result<bool, crate::runtime::RuntimeError> {
    if line.is_empty() {
        return Ok(true);
    }
    if line == "quit" || line == "exit" {
        return Ok(false);
    }
    let worker = runtime.clone();
    let prompt = line.to_string();
    let home = runtime.home.clone();
    match crate::secret::run_turn(
        &home,
        move || owner::turn(&worker, &prompt),
        crate::runtime::RuntimeError::Message,
    ) {
        Ok(output) => writeln!(stdout, "{output}")?,
        Err(err) => writeln!(stdout, "error: {err}")?,
    }
    stdout.flush()?;
    Ok(true)
}

fn latest_seq(runtime: &Runtime) -> u64 {
    owner::events(runtime, 0)
        .ok()
        .and_then(|events| events.last().map(|event| event.seq))
        .unwrap_or(0)
}

fn print_events(
    runtime: &Runtime,
    stdout: &mut io::Stdout,
    seen: u64,
) -> Result<u64, crate::runtime::RuntimeError> {
    let events = owner::events(runtime, seen).unwrap_or_default();
    let mut last = seen;
    for event in events {
        writeln!(stdout, "{}", event.notice)?;
        last = event.seq;
    }
    stdout.flush()?;
    Ok(last)
}

fn print_events_inline(
    runtime: &Runtime,
    stdout: &mut io::Stdout,
    seen: u64,
    current: &str,
) -> Result<u64, crate::runtime::RuntimeError> {
    let events = owner::events(runtime, seen).unwrap_or_default();
    if events.is_empty() {
        return Ok(seen);
    }
    let mut last = seen;
    write!(stdout, "\r\n")?;
    for event in events {
        writeln!(stdout, "{}", event.notice)?;
        last = event.seq;
    }
    write!(stdout, "> {current}")?;
    stdout.flush()?;
    Ok(last)
}

fn poll_stdin(timeout_ms: i32) -> bool {
    let mut poll = libc::pollfd {
        fd: io::stdin().as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    unsafe { libc::poll(&mut poll, 1, timeout_ms) > 0 }
}

pub fn apply_backspace(line: &mut String) -> bool {
    line.pop().is_some()
}

pub fn take_complete_utf8(pending: &mut Vec<u8>) -> Option<String> {
    match std::str::from_utf8(pending) {
        Ok(text) => {
            let owned = text.to_string();
            pending.clear();
            Some(owned)
        }
        Err(err) if err.error_len().is_none() => None,
        Err(_) => {
            pending.clear();
            Some(String::new())
        }
    }
}

fn set_raw(fd: i32) -> Option<libc::termios> {
    unsafe {
        let mut term = std::mem::zeroed::<libc::termios>();
        if libc::tcgetattr(fd, &mut term) != 0 {
            return None;
        }
        let original = term;
        term.c_lflag &= !(libc::ICANON | libc::ECHO);
        term.c_cc[libc::VMIN] = 0;
        term.c_cc[libc::VTIME] = 0;
        if libc::tcsetattr(fd, libc::TCSANOW, &term) != 0 {
            return None;
        }
        Some(original)
    }
}

fn restore(fd: i32, term: libc::termios) {
    unsafe {
        libc::tcsetattr(fd, libc::TCSANOW, &term);
    }
}
