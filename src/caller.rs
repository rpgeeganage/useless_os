use crate::policy::Policy;
use crate::runtime::Runtime;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::fs;
use std::sync::Mutex;

thread_local! {
    static CALLER: RefCell<Option<String>> = const { RefCell::new(None) };
    static CHANNEL: RefCell<Option<String>> = const { RefCell::new(None) };
    static REMOTE_BODY: RefCell<bool> = const { RefCell::new(false) };
    static REMOTE_MIND: RefCell<bool> = const { RefCell::new(false) };
}

const REMOTE_CONFIG: &[&str] = &[
    "wifi.list",
    "wifi.join",
    "wifi.status",
    "mail.setup",
    "mail.status",
    "secret.store",
    "secret.status",
    "watch.rehearse",
];

pub fn with_caller<T>(name: Option<String>, work: impl FnOnce() -> T) -> T {
    CALLER.with(|slot| *slot.borrow_mut() = name);
    let result = work();
    CALLER.with(|slot| *slot.borrow_mut() = None);
    result
}

pub fn current_caller() -> Option<String> {
    CALLER.with(|slot| slot.borrow().clone())
}

pub fn with_channel<T>(channel: Option<String>, work: impl FnOnce() -> T) -> T {
    CHANNEL.with(|slot| *slot.borrow_mut() = channel);
    let result = work();
    CHANNEL.with(|slot| *slot.borrow_mut() = None);
    result
}

pub fn current_channel() -> String {
    CHANNEL
        .with(|slot| slot.borrow().clone())
        .unwrap_or_else(|| "local".into())
}

pub fn with_remote_body<T>(work: impl FnOnce() -> T) -> T {
    REMOTE_BODY.with(|slot| *slot.borrow_mut() = true);
    let result = work();
    REMOTE_BODY.with(|slot| *slot.borrow_mut() = false);
    result
}

pub fn remote_body() -> bool {
    REMOTE_BODY.with(|slot| *slot.borrow())
}

pub fn with_remote_mind<T>(work: impl FnOnce() -> T) -> T {
    REMOTE_MIND.with(|slot| *slot.borrow_mut() = true);
    let result = work();
    REMOTE_MIND.with(|slot| *slot.borrow_mut() = false);
    result
}

pub fn remote_mind() -> bool {
    REMOTE_MIND.with(|slot| *slot.borrow())
}

pub fn record_turn(_home: &crate::state::Home, _user: &str, _reply: &str) {
    // History is written by mind::append_turn into the scoped caller record.
}

static TASKS: Mutex<Vec<Value>> = Mutex::new(Vec::new());

pub fn reduced_actions(policy: &Policy) -> Vec<String> {
    let mut actions: Vec<String> = policy
        .guest_subset()
        .actions
        .into_iter()
        .filter(|action| action != "script.run" && policy.allows(action))
        .collect();
    for extra in REMOTE_CONFIG {
        if *extra == "watch.rehearse" && crate::caller::current_caller().is_none() {
            continue;
        }
        if policy.allows(extra) && !actions.iter().any(|item| item == extra) {
            actions.push((*extra).into());
        }
    }
    for extra in crate::agentjob::ACTIONS {
        if policy.allows(extra) && !actions.iter().any(|item| item == extra) {
            actions.push((*extra).into());
        }
    }
    actions
}

pub fn allows(policy: &Policy, action: &str) -> bool {
    reduced_actions(policy).iter().any(|item| item == action)
}

pub fn mind_actions(policy: &Policy) -> Vec<String> {
    policy
        .guest_subset()
        .actions
        .into_iter()
        .filter(|action| action != "script.run" && policy.allows(action))
        .collect()
}

pub fn mind_allows(policy: &Policy, action: &str) -> bool {
    mind_actions(policy).iter().any(|item| item == action)
}

pub fn task_visible(task: &Value) -> bool {
    let Some(name) = current_caller() else {
        return true;
    };
    task.get("caller")
        .and_then(|value| value.as_str())
        .is_some_and(|caller| caller == name)
}

pub fn safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}

pub fn execute(
    runtime: &Runtime,
    action: &str,
    target: Option<&str>,
    text: Option<&str>,
) -> Result<String, String> {
    let bundle = runtime.current_bundle().map_err(|err| err.to_string())?;
    if !allows(&bundle.policy, action) {
        return Err(format!("{action} is not available to a remote caller"));
    }
    runtime
        .execute(action, target, text)
        .map_err(|err| err.to_string())
}

pub fn new_id(prefix: &str) -> String {
    format!("{prefix}-{}", hex::encode(rand::random::<[u8; 8]>()))
}

pub fn save_task(home: &crate::state::Home, task: &Value) -> Result<(), String> {
    let dir = home.mind_dir().join("a2a");
    fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
    let id = task
        .get("id")
        .and_then(|value| value.as_str())
        .ok_or_else(|| "task id is required".to_string())?;
    if !safe_id(id) {
        return Err("task id is invalid".into());
    }
    fs::write(
        dir.join(format!("{id}.json")),
        serde_json::to_vec_pretty(task).map_err(|err| err.to_string())?,
    )
    .map_err(|err| err.to_string())?;
    let mut tasks = TASKS.lock().map_err(|err| err.to_string())?;
    tasks.retain(|item| item.get("id") != task.get("id"));
    tasks.push(task.clone());
    Ok(())
}

pub fn load_task(home: &crate::state::Home, id: &str) -> Result<Value, String> {
    if !safe_id(id) {
        return Err(format!("task {id} was not found"));
    }
    let path = home.mind_dir().join("a2a").join(format!("{id}.json"));
    let raw = fs::read_to_string(path).map_err(|_| format!("task {id} was not found"))?;
    serde_json::from_str(&raw).map_err(|err| err.to_string())
}

pub fn list_tasks(home: &crate::state::Home) -> Vec<Value> {
    let dir = home.mind_dir().join("a2a");
    let mut tasks = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            if let Ok(raw) = fs::read_to_string(entry.path()) {
                if let Ok(value) = serde_json::from_str(&raw) {
                    tasks.push(value);
                }
            }
        }
    }
    tasks
}

pub fn prompt_text(parts: &Value) -> String {
    let Some(items) = parts.as_array() else {
        return String::new();
    };
    items
        .iter()
        .filter_map(|part| {
            part.get("text")
                .and_then(|value| value.as_str())
                .or_else(|| part.get("content").and_then(|value| value.as_str()))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn jsonrpc_ok(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

pub fn jsonrpc_err(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::Policy;

    #[test]
    fn remote_caller_list_drops_script_run() {
        let policy: Policy = serde_json::from_str(
            r#"{
              "version": 1,
              "filesystem": { "read": ["workspace"], "write": ["workspace"] },
              "network": { "default": "deny", "allow": [] },
              "guests": { "max": 1 },
              "actions": ["health.read", "script.run"]
            }"#,
        )
        .unwrap();
        let actions = reduced_actions(&policy);
        assert!(actions.iter().any(|item| item == "health.read"));
        assert!(!actions.iter().any(|item| item == "script.run"));
        assert!(!allows(&policy, "script.run"));
        assert!(!allows(&policy, "shell"));
    }

    #[test]
    fn remote_caller_list_keeps_wifi_and_smtp_config() {
        let policy: Policy = serde_json::from_str(
            r#"{
              "version": 1,
              "filesystem": { "read": ["workspace"], "write": ["workspace"] },
              "network": { "default": "deny", "allow": [] },
              "guests": { "max": 1 },
              "actions": ["health.read", "script.run", "wifi.join", "mail.setup", "secret.store"]
            }"#,
        )
        .unwrap();
        let actions = reduced_actions(&policy);
        assert!(actions.iter().any(|item| item == "wifi.join"));
        assert!(actions.iter().any(|item| item == "mail.setup"));
        assert!(actions.iter().any(|item| item == "secret.store"));
        assert!(!actions.iter().any(|item| item == "script.run"));
    }

    #[test]
    fn remote_mind_list_drops_owner_jobs() {
        let policy: Policy = serde_json::from_str(
            r#"{
              "version": 1,
              "filesystem": { "read": ["workspace"], "write": ["workspace"] },
              "network": { "default": "deny", "allow": [] },
              "guests": { "max": 1 },
              "actions": ["health.read", "script.run", "wifi.join", "pkg.install", "file.read"]
            }"#,
        )
        .unwrap();
        let actions = mind_actions(&policy);
        assert!(actions.iter().any(|item| item == "health.read"));
        assert!(actions.iter().any(|item| item == "file.read"));
        assert!(!actions.iter().any(|item| item == "script.run"));
        assert!(!actions.iter().any(|item| item == "wifi.join"));
        assert!(!actions.iter().any(|item| item == "pkg.install"));
        assert!(!mind_allows(&policy, "script.run"));
    }
}
