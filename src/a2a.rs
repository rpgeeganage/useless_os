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
        "description": "Useless OS represents this computer as an agent. Delegate a task with a configured model or discover permitted tools at /a2c/tools. Skills describe workflows. Each action needs permission.",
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
            "pairing": bundle.as_ref().and_then(|_| crate::pair::discovery(&runtime.home)),
            "model": bundle.as_ref().map(|item| item.llm.model.name.clone()),
            "driver": bundle.as_ref().map(|item| item.llm.driver.clone()),
            "capacity": crate::capacity::notice(&runtime.home),
            "mode": bundle.as_ref().map(|item| crate::provider::active_mode(&runtime.home, item)),
            "reasoning": bundle.as_ref().map(|item| crate::provider::status(&runtime.home, item)["reasoning"].clone()),
            "tools_path": "/a2c/tools",
            "direct_actions": bundle.as_ref().map(|item| caller::discovery_actions(runtime, &item.policy))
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
        "handover/offer" | "HandoverOffer" => handover_offer(runtime, id, &params),
        "handover/accept" | "HandoverAccept" => handover_accept(runtime, id, &params),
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
    let prompt = match message.pointer("/metadata/useless/agent") {
        None => text.trim().to_owned(),
        Some(name) => match crate::factory::role_prompt(
            runtime,
            name.as_str().unwrap_or_default(),
            text.trim(),
        ) {
            Ok(prompt) => prompt,
            Err(err) => return caller::jsonrpc_err(id, -32602, &err),
        },
    };
    let caller_id = caller::current_caller().unwrap_or_else(|| "owner".into());
    let message_id = message
        .get("messageId")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string();
    if let Some(stored) =
        crate::agentjob::recall_op(&runtime.home, &caller_id, "a2a", &message_id, &prompt)
    {
        if stored.contains("\"state\":\"conflict\"") {
            return caller::jsonrpc_err(id, -32009, "operation id reused with a changed payload");
        }
        if stored.contains("\"state\":\"unknown\"") {
            return caller::jsonrpc_err(id, -32010, "operation outcome is unknown");
        }
        if let Ok(value) = serde_json::from_str::<Value>(&stored) {
            return caller::jsonrpc_ok(id, value);
        }
    }
    if let Err(stored) =
        crate::agentjob::claim_op(&runtime.home, &caller_id, "a2a", &message_id, &prompt)
    {
        if stored.contains("\"state\":\"conflict\"") {
            return caller::jsonrpc_err(id, -32009, "operation id reused with a changed payload");
        }
        return caller::jsonrpc_err(id, -32010, "operation outcome is unknown");
    }
    let task_id = caller::new_id("task");
    let context_id = message
        .get("contextId")
        .and_then(|value| value.as_str())
        .map(|value| value.to_string())
        .unwrap_or_else(|| caller::new_id("ctx"));
    if let Some(previous) = crate::job::unverified_successor(&runtime.home, &context_id) {
        return caller::jsonrpc_err(
            id,
            -32012,
            &format!("previous task {previous} has no verified deliverable"),
        );
    }
    let started = std::time::SystemTime::now();
    let _ = crate::job::bind(&runtime.home, &task_id, text.trim(), started);
    let mut user = json!({
        "messageId": if message_id.is_empty() { caller::new_id("msg") } else { message_id.clone() },
        "role": "ROLE_USER",
        "parts": [{ "text": text }],
        "contextId": context_id
    });
    if let Some(name) = message.pointer("/metadata/useless/agent") {
        user["metadata"] = json!({"useless":{"agent":name}});
    }
    let working = json!({
        "id": task_id,
        "contextId": context_id,
        "status": { "state": "TASK_STATE_WORKING" },
        "history": [user.clone()],
        "caller": caller::current_caller()
    });
    if let Err(err) = caller::save_task(&runtime.home, &working) {
        return caller::jsonrpc_err(id, -32011, &format!("task was not accepted: {err}"));
    }
    let observation = crate::eval::Observation::task(runtime, &task_id);
    match crate::caller::with_channel(Some("a2a".into()), || {
        crate::owner::turn_remote_ids(
            runtime,
            &prompt,
            caller::current_caller(),
            Some(task_id.clone()),
            Some(context_id.clone()),
        )
    }) {
        Ok(reply) => {
            caller::record_turn(&runtime.home, text.trim(), &reply);
            let workspace = runtime.home.workspace_dir();
            let job = crate::job::check(&runtime.home, &task_id, &workspace, text.trim());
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
                "caller": caller::current_caller(),
                "job": job
            });
            if let Err(err) = caller::save_task(&runtime.home, &task) {
                if let Some(observation) = observation {
                    observation.finish_task(&job, None);
                }
                return caller::jsonrpc_err(id, -32011, &format!("task outcome unknown: {err}"));
            }
            if let Some(observation) = observation {
                observation.finish_task(&job, Some(true));
            }
            let result = json!({ "task": task });
            crate::agentjob::store_op(
                &runtime.home,
                &caller_id,
                "a2a",
                &message_id,
                &prompt,
                &result.to_string(),
            );
            caller::jsonrpc_ok(id, result)
        }
        Err(err) => {
            caller::record_turn(&runtime.home, text.trim(), &err.to_string());
            let workspace = runtime.home.workspace_dir();
            let job = crate::job::check(&runtime.home, &task_id, &workspace, text.trim());
            let task = json!({
                "id": task_id,
                "contextId": context_id,
                "status": { "state": "TASK_STATE_FAILED", "message": err.to_string() },
                "history": [user],
                "caller": caller::current_caller(),
                "job": job
            });
            if let Err(save_err) = caller::save_task(&runtime.home, &task) {
                if let Some(observation) = observation {
                    observation.finish_task(&job, None);
                }
                return caller::jsonrpc_err(
                    id,
                    -32011,
                    &format!("task outcome unknown: {save_err}"),
                );
            }
            if let Some(observation) = observation {
                observation.finish_task(&job, Some(false));
            }
            let result = json!({ "task": task });
            crate::agentjob::store_op(
                &runtime.home,
                &caller_id,
                "a2a",
                &message_id,
                &prompt,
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

fn handover_offer(runtime: &Runtime, id: Value, params: &Value) -> Value {
    let recipient = params
        .get("to_actor")
        .or_else(|| params.get("recipient"))
        .and_then(|value| value.as_str())
        .unwrap_or("");
    if recipient.is_empty() {
        return caller::jsonrpc_err(id, -32602, "recipient is required");
    }
    match crate::agentjob::protocol_execute(
        runtime,
        crate::context::Origin::A2A,
        "handover.offer",
        Some(recipient),
        None,
    ) {
        Ok(output) => caller::jsonrpc_ok(
            id,
            serde_json::from_str(&output).unwrap_or(json!({ "output": output })),
        ),
        Err(err) => caller::jsonrpc_err(id, -32003, &err),
    }
}

fn handover_accept(runtime: &Runtime, id: Value, params: &Value) -> Value {
    let handover_id = params
        .get("handover_id")
        .or_else(|| params.get("id"))
        .and_then(|value| value.as_str())
        .unwrap_or("");
    if handover_id.is_empty() {
        return caller::jsonrpc_err(id, -32602, "handover id is required");
    }
    match crate::agentjob::protocol_execute(
        runtime,
        crate::context::Origin::A2A,
        "handover.accept",
        Some(handover_id),
        None,
    ) {
        Ok(output) => caller::jsonrpc_ok(
            id,
            serde_json::from_str(&output).unwrap_or(json!({ "output": output })),
        ),
        Err(err) => caller::jsonrpc_err(id, -32003, &err),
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
