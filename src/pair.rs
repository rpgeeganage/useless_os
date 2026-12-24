//! The operator approves fingerprints locally. No pending accounts or bearer
//! credentials are sent to a public registration endpoint.
use crate::{auth, bundle::hash_bytes, state::Home, Runtime};
use serde_json::{json, Value};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(clap::Subcommand)]
pub enum Command {
    /// Approve a named protocol caller, optionally with read/export of its own events.
    Approve {
        name: String,
        #[arg(long)]
        device: String,
        /// Deadline in Unix seconds, at most 15 minutes ahead.
        #[arg(long)]
        expires_at: u64,
        #[arg(long, value_parser = digest)]
        caller_sha256: [u8; 32],
        #[arg(long, value_parser = digest)]
        eval_self_export_sha256: Option<[u8; 32]>,
    },
}

fn digest(raw: &str) -> Result<[u8; 32], String> {
    let mut result = [0; 32];
    hex::decode_to_slice(raw, &mut result).map_err(|_| "expected 64 hexadecimal digits")?;
    Ok(result)
}

fn device_id(home: &Home) -> Option<String> {
    let config = home.load_config().ok()?;
    Some(hash_bytes(config.owner_pub.as_bytes()))
}

pub(crate) fn discovery(home: &Home) -> Option<Value> {
    Some(
        json!({"version":1, "approval":"local", "device_id":device_id(home)?,
        "auth_enabled":auth::enabled(home)}),
    )
}

pub fn run(runtime: &Runtime, command: Command) -> Result<String, String> {
    let Command::Approve {
        name,
        device,
        expires_at,
        caller_sha256,
        eval_self_export_sha256,
    } = command;
    runtime.current_bundle().map_err(|err| err.to_string())?;
    if device_id(&runtime.home).as_deref() != Some(&device) {
        return Err("pairing request belongs to a different device".into());
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|err| err.to_string())?
        .as_secs();
    if expires_at <= now || expires_at - now > 900 {
        return Err("invalid pairing deadline, check clocks and request approval again".into());
    }
    if eval_self_export_sha256 == Some(caller_sha256) {
        return Err("caller and evaluator need separate credentials".into());
    }
    auth::pair_caller(
        &runtime.home,
        &name,
        hex::encode(caller_sha256),
        eval_self_export_sha256,
    )?;
    Ok(
        json!({"approved":name, "requested_eval_self_export":eval_self_export_sha256.is_some()})
            .to_string(),
    )
}
