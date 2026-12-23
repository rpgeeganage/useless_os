use crate::runtime::{Runtime, RuntimeError};
use std::fs;
use std::thread;
use std::time::Duration;

pub fn serve(runtime: &Runtime, name: &str) -> Result<String, RuntimeError> {
    let home = crate::state::Home::for_guest(&runtime.home.root, name);
    home.ensure_layout()?;
    let mut context = crate::context::RequestContext::new(
        crate::context::Origin::Guest,
        crate::context::Actor::Guest(name.to_string()),
    );
    if let Some(parent) = runtime.context.parent_request_id.clone().or_else(|| {
        if runtime.context.request_id.is_empty() {
            None
        } else {
            Some(runtime.context.request_id.clone())
        }
    }) {
        context = context.with_parent(parent);
    }
    let guest = Runtime::from_home(home, runtime.trusted_dir.clone()).for_request(context);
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
