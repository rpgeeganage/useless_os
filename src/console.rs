use crate::owner;
use crate::runtime::Runtime;
use std::io::{self, BufRead, Write};

pub fn run(runtime: &Runtime) -> Result<String, crate::runtime::RuntimeError> {
    owner::ensure(runtime)?;
    let stdin = io::stdin();
    let mut stdout = io::stdout();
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
        match owner::turn(runtime, line) {
            Ok(output) => writeln!(stdout, "{output}")?,
            Err(err) => writeln!(stdout, "error: {err}")?,
        }
        stdout.flush()?;
    }
    Ok("console closed".into())
}
