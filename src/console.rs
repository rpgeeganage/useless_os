use crate::runtime::Runtime;
use std::io::{self, BufRead, Write};

pub fn run(runtime: &Runtime) -> Result<String, crate::runtime::RuntimeError> {
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    let mut history = Vec::new();
    writeln!(stdout, "Useless OS. Tell me what you want. quit exits.")?;

    loop {
        write!(stdout, "> ")?;
        stdout.flush()?;

        let mut line = String::new();
        if stdin.lock().read_line(&mut line)? == 0 {
            break;
        }
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if line == "quit" || line == "exit" {
            break;
        }
        match runtime.turn(line, &history) {
            Ok(output) => {
                writeln!(stdout, "{output}")?;
                history.push(format!("user: {line}"));
                history.push(format!("agent: {output}"));
            }
            Err(err) => writeln!(stdout, "error: {err}")?,
        }
        stdout.flush()?;
    }
    Ok("console closed".into())
}
