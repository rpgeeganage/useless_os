use crate::runtime::{Runtime, RuntimeError};
use std::fs;
use std::thread;
use std::time::Duration;

pub fn serve(runtime: &Runtime, name: &str) -> Result<String, RuntimeError> {
    let home = crate::state::Home::for_guest(&runtime.home.root, name);
    home.ensure_layout()?;
    let guest = Runtime {
        home,
        trusted_dir: runtime.trusted_dir.clone(),
    };
    let inbox = guest.home.agent_dir(name).join("inbox");
    let outbox = guest.home.agent_dir(name).join("outbox");
    loop {
        if inbox.exists() {
            let message = fs::read_to_string(&inbox)?;
            let _ = fs::remove_file(&inbox);
            let reply = match guest.turn(message.trim(), &[]) {
                Ok(text) => text,
                Err(err) => format!("error: {err}"),
            };
            fs::write(&outbox, reply)?;
        }
        thread::sleep(Duration::from_millis(20));
    }
}
