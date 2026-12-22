use crate::bundle::Bundle;
use crate::llm::{self, LlmState};
use crate::policy::Policy;
use crate::selfmodel::SelfModel;
use crate::state::{GuestRecord, Home, StateError};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum GateError {
    #[error("{0}")]
    Denied(String),
    #[error(transparent)]
    State(#[from] StateError),
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Llm(#[from] llm::LlmError),
}

pub struct Request<'a> {
    pub action: &'a str,
    pub target: Option<&'a str>,
    pub text: Option<&'a str>,
}

pub fn execute(home: &Home, bundle: &Bundle, request: Request<'_>) -> Result<String, GateError> {
    if !home.is_booted() {
        return Err(GateError::State(StateError::NotBooted));
    }
    if !bundle.policy.allows(request.action) {
        audit(home, request.action, "deny", "action not in policy")?;
        return Err(GateError::Denied(format!(
            "action {} is not allowed",
            request.action
        )));
    }

    let result = match request.action {
        "self.read" => read_self(home, bundle),
        "prompt.read" => read_prompt(home, &bundle.policy),
        "llm.read" => read_llm(home, bundle),
        "mind.ask" => ask_mind(home, bundle, request.text),
        "file.read" => read_file(home, &bundle.policy, request.target),
        "file.write" => write_file(home, &bundle.policy, request.target, request.text),
        "guest.spawn" => spawn_guest(home, &bundle.policy, request.target),
        "guest.list" => list_guests(home),
        "guest.kill" => kill_guest(home, request.target),
        other => Err(GateError::Denied(format!("unknown action {other}"))),
    };

    match &result {
        Ok(_) => audit(home, request.action, "allow", "")?,
        Err(GateError::Denied(reason)) => audit(home, request.action, "deny", reason)?,
        Err(_) => audit(home, request.action, "error", "runtime error")?,
    }
    result
}

fn read_self(home: &Home, bundle: &Bundle) -> Result<String, GateError> {
    let guests = refresh_guests(home)?;
    let model = SelfModel {
        device: "Useless OS".into(),
        booted: true,
        prompt_hash: bundle.prompt_hash.clone(),
        policy_hash: bundle.policy_hash.clone(),
        bundle_hash: bundle.bundle_hash.clone(),
        llm_driver: bundle.llm.driver.clone(),
        llm_model: bundle.llm.model.name.clone(),
        llm_model_hash: bundle.model_hash.clone(),
        rights: bundle.policy.actions.clone(),
        guests,
        health: "ok".into(),
    };
    fs::write(home.self_path(), serde_json::to_vec_pretty(&model)?)?;
    Ok(serde_json::to_string_pretty(&model)?)
}

fn read_prompt(home: &Home, policy: &Policy) -> Result<String, GateError> {
    if !policy.can_read("prompt") {
        return Err(GateError::Denied("prompt read is not allowed".into()));
    }
    Ok(fs::read_to_string(home.vault_dir().join("prompt.md"))?)
}

fn read_llm(home: &Home, bundle: &Bundle) -> Result<String, GateError> {
    let state = LlmState {
        driver: bundle.llm.driver.clone(),
        model: bundle.llm.model.name.clone(),
        model_hash: bundle.model_hash.clone(),
        manifest_hash: bundle.llm_hash.clone(),
    };
    fs::write(home.llm_state_path(), serde_json::to_vec_pretty(&state)?)?;
    Ok(serde_json::to_string_pretty(&state)?)
}

fn ask_mind(home: &Home, bundle: &Bundle, text: Option<&str>) -> Result<String, GateError> {
    let user = text.unwrap_or("").trim();
    if user.is_empty() {
        return Err(GateError::Denied("mind.ask text is required".into()));
    }
    if !bundle.policy.allows_driver(&bundle.llm.driver) {
        return Err(GateError::Denied(format!(
            "llm driver {} is not allowed by policy",
            bundle.llm.driver
        )));
    }
    let model_path = llm::verify_model(&home.vault_dir(), &bundle.llm)?;
    let driver = llm::driver_by_name(&bundle.llm.driver)?;
    Ok(driver.complete(&model_path, &bundle.prompt, user, &bundle.llm.runtime)?)
}

fn read_file(home: &Home, policy: &Policy, target: Option<&str>) -> Result<String, GateError> {
    if !policy.can_read("workspace") {
        return Err(GateError::Denied("workspace read is not allowed".into()));
    }
    let path = workspace_path(home, target)?;
    Ok(fs::read_to_string(path)?)
}

fn write_file(
    home: &Home,
    policy: &Policy,
    target: Option<&str>,
    text: Option<&str>,
) -> Result<String, GateError> {
    if !policy.can_write("workspace") {
        return Err(GateError::Denied("workspace write is not allowed".into()));
    }
    let path = workspace_path(home, target)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&path, text.unwrap_or(""))?;
    Ok(format!("wrote {}", target.unwrap_or("")))
}

fn spawn_guest(home: &Home, policy: &Policy, target: Option<&str>) -> Result<String, GateError> {
    let name = target.ok_or_else(|| GateError::Denied("guest name is required".into()))?;
    if name.is_empty() || name.contains('/') || name.contains("..") {
        return Err(GateError::Denied("guest name is invalid".into()));
    }
    let mut guests = refresh_guests(home)?;
    if guests.iter().any(|guest| guest.name == name && guest.alive) {
        return Err(GateError::Denied(format!("guest {name} is already running")));
    }
    let alive = guests.iter().filter(|guest| guest.alive).count();
    if alive >= policy.guests.max {
        return Err(GateError::Denied("guest limit reached".into()));
    }

    let child = Command::new("sleep")
        .arg("3600")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    guests.retain(|guest| guest.name != name);
    guests.push(GuestRecord {
        name: name.to_string(),
        pid: child.id(),
        alive: true,
    });
    home.save_guests(&guests)?;
    Ok(format!("spawned {name} pid {}", child.id()))
}

fn list_guests(home: &Home) -> Result<String, GateError> {
    let guests = refresh_guests(home)?;
    Ok(serde_json::to_string_pretty(&guests)?)
}

fn kill_guest(home: &Home, target: Option<&str>) -> Result<String, GateError> {
    let name = target.ok_or_else(|| GateError::Denied("guest name is required".into()))?;
    let mut guests = refresh_guests(home)?;
    let guest = guests
        .iter_mut()
        .find(|guest| guest.name == name)
        .ok_or_else(|| GateError::Denied(format!("guest {name} was not found")))?;
    if guest.alive {
        unsafe {
            libc::kill(guest.pid as i32, libc::SIGTERM);
        }
        guest.alive = false;
    }
    home.save_guests(&guests)?;
    Ok(format!("killed {name}"))
}

fn refresh_guests(home: &Home) -> Result<Vec<GuestRecord>, GateError> {
    let mut guests = home.load_guests()?;
    for guest in &mut guests {
        if guest.alive && !pid_alive(guest.pid) {
            guest.alive = false;
        }
    }
    home.save_guests(&guests)?;
    Ok(guests)
}

fn pid_alive(pid: u32) -> bool {
    unsafe { libc::kill(pid as i32, 0) == 0 }
}

fn workspace_path(home: &Home, target: Option<&str>) -> Result<PathBuf, GateError> {
    let target = target.ok_or_else(|| GateError::Denied("path is required".into()))?;
    crate::paths::confined_join(&home.workspace_dir(), Path::new(target))
        .map_err(|_| GateError::Denied("path escapes the workspace".into()))
}

fn audit(home: &Home, action: &str, decision: &str, detail: &str) -> Result<(), GateError> {
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(home.audit_path())?;
    let line = serde_json::json!({
        "action": action,
        "decision": decision,
        "detail": detail,
    });
    writeln!(file, "{line}")?;
    Ok(())
}

pub fn install_vault(home: &Home, bundle: &Bundle, trusted_dir: &Path) -> Result<(), GateError> {
    fs::write(home.vault_dir().join("prompt.md"), &bundle.prompt)?;
    fs::write(home.vault_dir().join("policy.json"), &bundle.policy_raw)?;
    install_llm(home, bundle, trusted_dir)?;
    fs::write(home.vault_dir().join("bundle.hash"), &bundle.bundle_hash)?;
    Ok(())
}

pub fn install_llm(home: &Home, bundle: &Bundle, trusted_dir: &Path) -> Result<(), GateError> {
    fs::write(home.vault_dir().join("llm.json"), &bundle.llm_raw)?;
    let source = llm::verify_model(trusted_dir, &bundle.llm)?;
    let dest = llm::confined_model_path(&home.vault_dir(), &bundle.llm.model.file)?;
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(&source, &dest)?;
    let copied = llm::hash_file(&dest)?;
    if copied != bundle.model_hash {
        return Err(GateError::Denied(
            "vault model hash does not match the verified bundle".into(),
        ));
    }
    let state = LlmState {
        driver: bundle.llm.driver.clone(),
        model: bundle.llm.model.name.clone(),
        model_hash: bundle.model_hash.clone(),
        manifest_hash: bundle.llm_hash.clone(),
    };
    fs::write(home.llm_state_path(), serde_json::to_vec_pretty(&state)?)?;
    Ok(())
}

pub fn load_vault_bundle(home: &Home) -> Result<Bundle, GateError> {
    crate::bundle::load_unsigned(&home.vault_dir()).map_err(|err| GateError::Denied(err.to_string()))
}
