use crate::runtime::Runtime;
use std::io::{self, BufRead, Write};

pub fn run(runtime: &Runtime) -> Result<String, crate::runtime::RuntimeError> {
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    writeln!(stdout, "Useless OS console. Type help.")?;
    stdout.flush()?;

    for line in stdin.lock().lines() {
        let line = line?;
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if line == "quit" || line == "exit" {
            break;
        }
        match dispatch(runtime, line) {
            Ok(output) => writeln!(stdout, "{output}")?,
            Err(err) => writeln!(stdout, "error: {err}")?,
        }
        stdout.flush()?;
    }
    Ok("console closed".into())
}

fn dispatch(runtime: &Runtime, line: &str) -> Result<String, crate::runtime::RuntimeError> {
    let mut parts = line.splitn(3, ' ');
    let command = parts.next().unwrap_or("");
    match command {
        "help" => Ok(help_text()),
        "status" => runtime
            .current_bundle()
            .map(|bundle| format!("booted {}", bundle.bundle_hash)),
        "self" => runtime.execute("self.read", None, None),
        "prompt" => runtime.execute("prompt.read", None, None),
        "llm" => runtime.llm_status(),
        "ask" => {
            let text = line.strip_prefix("ask").unwrap_or("").trim();
            runtime.execute("mind.ask", None, Some(text))
        }
        "read" => runtime.execute("file.read", parts.next(), None),
        "write" => {
            let path = parts.next();
            let text = parts.next().unwrap_or("");
            runtime.execute("file.write", path, Some(text))
        }
        "spawn" => runtime.execute("guest.spawn", parts.next(), None),
        "guests" => runtime.execute("guest.list", None, None),
        "kill" => runtime.execute("guest.kill", parts.next(), None),
        other => Err(crate::runtime::RuntimeError::Message(format!(
            "unknown console command {other}"
        ))),
    }
}

fn help_text() -> String {
    [
        "help",
        "status",
        "self",
        "prompt",
        "llm",
        "ask <text>",
        "read <path>",
        "write <path> <text>",
        "spawn <name>",
        "guests",
        "kill <name>",
        "quit",
    ]
    .join("\n")
}
