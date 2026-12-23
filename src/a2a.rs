use crate::caller;
use crate::runtime::Runtime;
use serde_json::{json, Value};

pub fn agent_card(runtime: &Runtime, base: &str) -> Value {
    agent_card_for(runtime, base, crate::auth::enabled(&runtime.home))
}

pub fn agent_card_for(runtime: &Runtime, base: &str, auth_required: bool) -> Value {
    let bundle = runtime.current_bundle().ok();
    let skills = bundle
        .as_ref()
        .map(|item| {
            item.skills
                .skills
                .iter()
                .map(|skill| {
                    json!({
                        "id": skill.name,
                        "name": skill.name,
                        "description": skill.description,
                        "tags": ["useless-os"]
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    json!({
        "name": "Useless OS",
        "description": "Agent-first appliance. External agents send a task to the owning mind. The body runs typed actions.",
        "version": env!("CARGO_PKG_VERSION"),
        "supportedInterfaces": [
            {
                "url": format!("{base}/a2a"),
                "protocolBinding": "JSONRPC",
                "protocolVersion": "1.0"
            },
            {
                "url": format!("{base}/a2a"),
                "protocolBinding": "HTTP+JSON",
                "protocolVersion": "1.0"
            }
        ],
        "capabilities": {
            "streaming": false,
            "pushNotifications": false
        },
        "defaultInputModes": ["text/plain"],
        "defaultOutputModes": ["text/plain"],
        "skills": skills,
        "useless": {
            "auth_required": auth_required,
            "model": bundle.as_ref().map(|item| item.llm.model.name.clone()),
            "driver": bundle.as_ref().map(|item| item.llm.driver.clone()),
            "capacity": crate::capacity::notice(&runtime.home)
        }
    })
}

pub fn handle(runtime: &Runtime, body: &str) -> Value {
    let parsed: Value = match serde_json::from_str(body) {
        Ok(value) => value,
        Err(_) => return caller::jsonrpc_err(Value::Null, -32700, "parse error"),
    };
    if parsed.get("method").is_none() && parsed.get("message").is_some() {
        return send_message(runtime, Value::Null, &parsed);
    }
    let id = parsed.get("id").cloned().unwrap_or(Value::Null);
    let method = parsed
        .get("method")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let params = parsed.get("params").cloned().unwrap_or(json!({}));
    match method {
        "SendMessage" | "message/send" => send_message(runtime, id, &params),
        "GetTask" | "tasks/get" => get_task(runtime, id, &params),
        "ListTasks" | "tasks/list" => list_tasks(runtime, id),
        "CancelTask" | "tasks/cancel" => cancel_task(runtime, id, &params),
        _ => caller::jsonrpc_err(id, -32601, "method not found"),
    }
}

pub fn rest_send(runtime: &Runtime, body: &str) -> Value {
    let parsed: Value = serde_json::from_str(body).unwrap_or(json!({}));
    send_message(runtime, Value::Null, &parsed)
        .get("result")
        .cloned()
        .unwrap_or(json!({ "error": "send failed" }))
}

fn send_message(runtime: &Runtime, id: Value, params: &Value) -> Value {
    let message = params.get("message").cloned().unwrap_or(params.clone());
    let text = message
        .get("parts")
        .map(caller::prompt_text)
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            message
                .get("text")
                .and_then(|value| value.as_str())
                .map(|value| value.to_string())
        })
        .unwrap_or_default();
    if text.trim().is_empty() {
        return caller::jsonrpc_err(id, -32602, "message text is required");
    }
    let caller_id = caller::current_caller().unwrap_or_else(|| "owner".into());
    let message_id = message
        .get("messageId")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string();
    if let Some(stored) = crate::agentjob::recall_op(&runtime.home, &caller_id, "a2a", &message_id, text.trim()) {
        if stored.contains("\"state\":\"conflict\"") {
            return caller::jsonrpc_err(id, -32009, "operation id reused with a changed payload");
        }
        if let Ok(value) = serde_json::from_str::<Value>(&stored) {
            return caller::jsonrpc_ok(id, value);
        }
    }
    let task_id = caller::new_id("task");
    let context_id = message
        .get("contextId")
        .and_then(|value| value.as_str())
        .map(|value| value.to_string())
        .unwrap_or_else(|| caller::new_id("ctx"));
    let user = json!({
        "messageId": if message_id.is_empty() { caller::new_id("msg") } else { message_id.clone() },
        "role": "ROLE_USER",
        "parts": [{ "text": text }],
        "contextId": context_id
    });
    match crate::owner::turn_remote(runtime, text.trim(), caller::current_caller()) {
        Ok(reply) => {
            caller::record_turn(&runtime.home, text.trim(), &reply);
            let agent = json!({
                "messageId": caller::new_id("msg"),
                "role": "ROLE_AGENT",
                "parts": [{ "text": reply }],
                "contextId": context_id
            });
            let task = json!({
                "id": task_id,
                "contextId": context_id,
                "status": { "state": "TASK_STATE_COMPLETED" },
                "history": [user, agent.clone()],
                "artifacts": [{
                    "artifactId": caller::new_id("art"),
                    "parts": [{ "text": reply }]
                }],
                "caller": caller::current_caller()
            });
            let _ = caller::save_task(&runtime.home, &task);
            let result = json!({ "task": task });
            crate::agentjob::store_op(
                &runtime.home,
                &caller_id,
                "a2a",
                &message_id,
                text.trim(),
                &result.to_string(),
            );
            caller::jsonrpc_ok(id, result)
        }
        Err(err) => {
            caller::record_turn(&runtime.home, text.trim(), &err.to_string());
            let task = json!({
                "id": task_id,
                "contextId": context_id,
                "status": { "state": "TASK_STATE_FAILED", "message": err.to_string() },
                "history": [user],
                "caller": caller::current_caller()
            });
            let _ = caller::save_task(&runtime.home, &task);
            let result = json!({ "task": task });
            crate::agentjob::store_op(
                &runtime.home,
                &caller_id,
                "a2a",
                &message_id,
                text.trim(),
                &result.to_string(),
            );
            caller::jsonrpc_ok(id, result)
        }
    }
}

fn get_task(runtime: &Runtime, id: Value, params: &Value) -> Value {
    let task_id = params
        .get("id")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    match load_visible_task(runtime, task_id) {
        Ok(task) => caller::jsonrpc_ok(id, json!({ "task": task })),
        Err(err) => caller::jsonrpc_err(id, -32001, &err),
    }
}

fn list_tasks(runtime: &Runtime, id: Value) -> Value {
    let tasks: Vec<_> = caller::list_tasks(&runtime.home)
        .into_iter()
        .filter(caller::task_visible)
        .collect();
    caller::jsonrpc_ok(id, json!({ "tasks": tasks }))
}

fn cancel_task(runtime: &Runtime, id: Value, params: &Value) -> Value {
    let task_id = params
        .get("id")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    match load_visible_task(runtime, task_id) {
        Ok(mut task) => {
            let state = task
                .pointer("/status/state")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            if matches!(
                state,
                "TASK_STATE_COMPLETED" | "TASK_STATE_FAILED" | "TASK_STATE_CANCELED"
            ) {
                return caller::jsonrpc_err(id, -32002, "task is not cancelable");
            }
            task["status"] = json!({ "state": "TASK_STATE_CANCELED" });
            let _ = caller::save_task(&runtime.home, &task);
            caller::jsonrpc_ok(id, json!({ "task": task }))
        }
        Err(err) => caller::jsonrpc_err(id, -32001, &err),
    }
}

fn load_visible_task(runtime: &Runtime, task_id: &str) -> Result<Value, String> {
    if !caller::safe_id(task_id) {
        return Err(format!("task {task_id} was not found"));
    }
    let task = caller::load_task(&runtime.home, task_id)?;
    if caller::task_visible(&task) {
        Ok(task)
    } else {
        Err(format!("task {task_id} was not found"))
    }
}
