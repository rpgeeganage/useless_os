use crate::policy::Policy;
use crate::runtime::Runtime;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::fs;
use std::sync::Mutex;

thread_local! {
    static CALLER: RefCell<Option<String>> = const { RefCell::new(None) };
    static CHANNEL: RefCell<Option<String>> = const { RefCell::new(None) };
    static ORIGIN: RefCell<Option<crate::context::Origin>> = const { RefCell::new(None) };
    static SESSION: RefCell<Option<String>> = const { RefCell::new(None) };
    static PROVISIONING: RefCell<bool> = const { RefCell::new(false) };
    static REQUEST: RefCell<Option<String>> = const { RefCell::new(None) };
    static WORKSPACE: RefCell<Option<String>> = const { RefCell::new(None) };
    static DEADLINE: RefCell<Option<std::time::Instant>> = const { RefCell::new(None) };
}

const REMOTE_PRIVATE: &[&str] = &[
    "memory.read",
    "memory.write",
    "memory.find",
    "memory.forget",
    "world.read",
    "world.write",
    "world.find",
    "world.forget",
    "remind.set",
    "remind.list",
    "remind.cancel",
    "calendar.add",
    "calendar.list",
    "calendar.cancel",
    "mail.send",
    "mail.list",
    "mail.read",
    "mail.delete",
    "browse.open",
    "media.show",
];

const REMOTE_CONFIG: &[&str] = &[
    "wifi.list",
    "wifi.join",
    "wifi.status",
    "mail.setup",
    "mail.status",
    "secret.store",
    "secret.status",
    "watch.rehearse",
    "llm.read",
];

pub fn with_caller<T>(name: Option<String>, work: impl FnOnce() -> T) -> T {
    let previous = CALLER.with(|slot| slot.replace(name));
    let result = work();
    CALLER.with(|slot| *slot.borrow_mut() = previous);
    result
}

pub fn current_caller() -> Option<String> {
    CALLER.with(|slot| slot.borrow().clone())
}

pub fn with_workspace<T>(id: Option<String>, work: impl FnOnce() -> T) -> T {
    let previous = WORKSPACE.with(|slot| slot.replace(id));
    let result = work();
    WORKSPACE.with(|slot| *slot.borrow_mut() = previous);
    result
}

pub fn workspace_actor() -> Option<String> {
    current_caller().or_else(|| WORKSPACE.with(|slot| slot.borrow().clone()))
}

pub fn with_channel<T>(channel: Option<String>, work: impl FnOnce() -> T) -> T {
    let previous = CHANNEL.with(|slot| slot.replace(channel));
    let result = work();
    CHANNEL.with(|slot| *slot.borrow_mut() = previous);
    result
}

pub fn current_channel() -> String {
    CHANNEL
        .with(|slot| slot.borrow().clone())
        .unwrap_or_else(|| "local".into())
}

pub fn with_origin<T>(origin: crate::context::Origin, work: impl FnOnce() -> T) -> T {
    let previous = ORIGIN.with(|slot| slot.replace(Some(origin)));
    let result = work();
    ORIGIN.with(|slot| *slot.borrow_mut() = previous);
    result
}

pub fn current_origin() -> Option<crate::context::Origin> {
    ORIGIN.with(|slot| *slot.borrow())
}

pub fn with_session<T>(session: Option<String>, work: impl FnOnce() -> T) -> T {
    let previous = SESSION.with(|slot| slot.replace(session));
    let result = work();
    SESSION.with(|slot| *slot.borrow_mut() = previous);
    result
}

pub fn current_session() -> Option<String> {
    SESSION.with(|slot| slot.borrow().clone())
}

pub fn with_provisioning<T>(granted: bool, work: impl FnOnce() -> T) -> T {
    let previous = PROVISIONING.with(|slot| slot.replace(granted));
    let result = work();
    PROVISIONING.with(|slot| *slot.borrow_mut() = previous);
    result
}

pub fn with_request<T>(id: Option<String>, work: impl FnOnce() -> T) -> T {
    let previous = REQUEST.with(|slot| slot.replace(id));
    let result = work();
    REQUEST.with(|slot| *slot.borrow_mut() = previous);
    result
}

pub fn with_deadline<T>(deadline: Option<std::time::Instant>, work: impl FnOnce() -> T) -> T {
    let previous = DEADLINE.with(|slot| slot.replace(deadline));
    let result = work();
    DEADLINE.with(|slot| *slot.borrow_mut() = previous);
    result
}

pub fn deadline_expired() -> bool {
    DEADLINE.with(|slot| {
        slot.borrow()
            .is_some_and(|deadline| std::time::Instant::now() > deadline)
    })
}

pub fn current_request() -> Option<String> {
    REQUEST.with(|slot| slot.borrow().clone())
}

pub fn provisioning_granted() -> bool {
    if current_caller().is_none() {
        return true;
    }
    PROVISIONING.with(|slot| *slot.borrow())
}

fn needs_provisioning(action: &str) -> bool {
    matches!(
        action,
        "wifi.join"
            | "wifi.list"
            | "wifi.status"
            | "mail.setup"
            | "mail.status"
            | "secret.store"
            | "secret.status"
    )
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
        .filter(|action| {
            action != "script.run"
                && policy.allows(action)
                && !REMOTE_PRIVATE.iter().any(|private| private == action)
        })
        .collect();
    for extra in REMOTE_CONFIG {
        if *extra == "watch.rehearse" && crate::caller::current_caller().is_none() {
            continue;
        }
        if needs_provisioning(extra) && !provisioning_granted() {
            continue;
        }
        if policy.allows(extra) && !actions.iter().any(|item| item == extra) {
            actions.push((*extra).into());
        }
    }
    for extra in crate::agentjob::ACTIONS
        .iter()
        .chain(crate::factory::ACTIONS)
        .chain(crate::factory::SANDBOX_ACTIONS)
    {
        if policy.allows(extra) && !actions.iter().any(|item| item == extra) {
            actions.push((*extra).into());
        }
    }
    actions
}

pub fn allows(policy: &Policy, action: &str) -> bool {
    reduced_actions(policy).iter().any(|item| item == action)
}

/// Public discovery is a hint, never a grant. Both the agent card and ACP
/// advertise the same conservative A2C baseline, even to a local operator.
pub(crate) fn discovery_actions(runtime: &Runtime, policy: &Policy) -> Vec<String> {
    let mut actions = crate::rights::advertised(
        &runtime.home,
        policy,
        crate::rights::Actor::RemoteBody,
        crate::context::Origin::A2c,
    );
    actions.retain(|name| !needs_provisioning(name) && name != "watch.rehearse");
    actions
}

pub fn mind_actions(policy: &Policy) -> Vec<String> {
    let mut actions: Vec<String> = policy
        .guest_subset()
        .actions
        .into_iter()
        .filter(|action| {
            action != "script.run"
                && policy.allows(action)
                && !REMOTE_PRIVATE.iter().any(|private| private == action)
        })
        .collect();
    for extra in crate::agentjob::ACTIONS
        .iter()
        .chain(&["factory.plan", "factory.list", "sandbox.status"])
        .chain(crate::factory::DELEGATED)
    {
        if policy.allows(extra) && !actions.iter().any(|item| item == extra) {
            actions.push((*extra).into());
        }
    }
    actions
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
    crate::state::write_atomic_bytes(
        &dir.join(format!("{id}.json")),
        &serde_json::to_vec_pretty(task).map_err(|err| err.to_string())?,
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
    let mut task: Value = serde_json::from_str(&raw).map_err(|err| err.to_string())?;
    let state = task
        .pointer("/status/state")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    if state == "TASK_STATE_WORKING" {
        task["status"] = json!({
            "state": "TASK_STATE_FAILED",
            "message": "interrupted with outcome unknown"
        });
    }
    Ok(task)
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

    #[test]
    fn remote_mind_list_keeps_granted_agent_jobs() {
        let policy: Policy = serde_json::from_str(
            r#"{
              "version": 1,
              "filesystem": { "read": ["workspace"], "write": ["workspace"] },
              "network": { "default": "deny", "allow": [] },
              "guests": { "max": 1 },
              "actions": ["health.read", "file.read", "observe.read", "handover.offer"]
            }"#,
        )
        .unwrap();
        let actions = mind_actions(&policy);
        assert!(actions.iter().any(|item| item == "observe.read"));
        assert!(actions.iter().any(|item| item == "handover.offer"));
        assert!(!actions.iter().any(|item| item == "script.run"));
    }
}
