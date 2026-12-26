use crate::caller;
use crate::runtime::Runtime;
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, Write};

pub fn run_stdio(runtime: Runtime) -> Result<String, crate::runtime::RuntimeError> {
    runtime.current_bundle()?;
    crate::owner::ensure(&runtime)?;
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let replies =
            crate::caller::with_channel(Some("acp".into()), || handle_line(&runtime, &line));
        for reply in replies {
            writeln!(stdout, "{reply}")?;
        }
        stdout.flush()?;
    }
    Ok("acp closed".into())
}

pub fn handle_http(runtime: &Runtime, body: &str) -> Value {
    let replies = handle_line(runtime, body);
    replies
        .into_iter()
        .rev()
        .find(|value| value.get("id").is_some())
        .unwrap_or_else(|| caller::jsonrpc_err(Value::Null, -32603, "no response"))
}

pub fn handle(runtime: &Runtime, body: &str) -> Value {
    handle_http(runtime, body)
}

fn handle_line(runtime: &Runtime, line: &str) -> Vec<Value> {
    let parsed: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(_) => return vec![caller::jsonrpc_err(Value::Null, -32700, "parse error")],
    };
    let id = parsed.get("id").cloned();
    let method = parsed
        .get("method")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let params = parsed.get("params").cloned().unwrap_or(json!({}));
    if id.is_none() {
        return Vec::new();
    }
    let id = id.unwrap_or(Value::Null);
    match method {
        "initialize" => vec![caller::jsonrpc_ok(id, initialize(runtime))],
        "authenticate" => vec![caller::jsonrpc_ok(id, json!({}))],
        "session/new" => vec![caller::jsonrpc_ok(id, new_session(runtime))],
        "session/prompt" => prompt(runtime, id, &params),
        "session/cancel" => cancel(runtime, id, &params),
        "handover/offer" => handover_offer(runtime, id, &params),
        "handover/accept" => handover_accept(runtime, id, &params),
        _ => vec![caller::jsonrpc_err(id, -32601, "method not found")],
    }
}

fn initialize(runtime: &Runtime) -> Value {
    let bundle = runtime.current_bundle().ok();
    json!({
        "protocolVersion": 1,
        "agentCapabilities": {
            "loadSession": false,
            "promptCapabilities": {
                "image": false,
                "audio": false,
                "embeddedContext": false
            },
            "mcpCapabilities": {
                "http": false,
                "sse": false
            }
        },
        "agentInfo": {
            "name": "useless-os",
            "title": "Useless OS",
            "version": env!("CARGO_PKG_VERSION")
        },
        "authMethods": [],
        "useless": {
            "mode": bundle.as_ref().map(|item| crate::provider::active_mode(&runtime.home, item)),
            "reasoning": bundle.as_ref().map(|item| crate::provider::status(&runtime.home, item)["reasoning"].clone()),
            "tools_path": "/a2c/tools",
            "direct_actions": bundle.as_ref().map(|item| caller::discovery_actions(runtime, &item.policy))
        }
    })
}

fn new_session(runtime: &Runtime) -> Value {
    let session_id = caller::new_id("sess");
    let dir = runtime.home.mind_dir().join("acp");
    let _ = fs::create_dir_all(&dir);
    let record = json!({ "caller": caller::current_caller() });
    crate::state::write_atomic_bytes(
        &dir.join(format!("{session_id}.json")),
        &serde_json::to_vec_pretty(&record).unwrap_or_else(|_| b"{}\n".to_vec()),
    )
    .map_err(|err| err.to_string())
    .map(|_| json!({ "sessionId": session_id }))
    .unwrap_or_else(|err| {
        json!({
            "error": err,
            "sessionId": null
        })
    })
}

fn cancel(runtime: &Runtime, id: Value, params: &Value) -> Vec<Value> {
    let session_id = params
        .get("sessionId")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    if let Err(err) = require_session(runtime, session_id) {
        return vec![caller::jsonrpc_err(id, -32001, &err)];
    }
    if crate::owner::busy(runtime) {
        return vec![caller::jsonrpc_err(
            id,
            -32000,
            "this cut finishes the turn before it replies; cancel cannot stop a live turn",
        )];
    }
    vec![caller::jsonrpc_ok(id, json!({}))]
}

fn prompt(runtime: &Runtime, id: Value, params: &Value) -> Vec<Value> {
    let session_id = params
        .get("sessionId")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    if let Err(err) = require_session(runtime, session_id) {
        return vec![caller::jsonrpc_err(id, -32001, &err)];
    }
    let text = match params.get("prompt") {
        Some(Value::String(value)) => value.clone(),
        Some(value) => caller::prompt_text(value),
        None => String::new(),
    };
    if text.trim().is_empty() {
        return vec![caller::jsonrpc_err(id, -32602, "prompt text is required")];
    }
    let worker = runtime.clone();
    let prompt = text.trim().to_string();
    let caller = crate::caller::current_caller();
    let caller_id = caller.clone().unwrap_or_else(|| "owner".into());
    let op_id = format!("{session_id}:{}", id);
    if let Some(stored) =
        crate::agentjob::recall_op(&runtime.home, &caller_id, "acp", &op_id, &prompt)
    {
        if stored.contains("\"state\":\"conflict\"") {
            return vec![caller::jsonrpc_err(
                id,
                -32009,
                "operation id reused with a changed payload",
            )];
        }
        if stored.contains("\"state\":\"unknown\"") {
            return vec![caller::jsonrpc_err(
                id,
                -32010,
                "operation outcome is unknown",
            )];
        }
        if let Ok(value) = serde_json::from_str::<Vec<Value>>(&stored) {
            return value;
        }
    }
    if crate::agentjob::claim_op(&runtime.home, &caller_id, "acp", &op_id, &prompt).is_err() {
        return vec![caller::jsonrpc_err(
            id,
            -32010,
            "operation outcome is unknown",
        )];
    }
    let prompt_for_turn = prompt.clone();
    match crate::secret::run_turn(
        &runtime.home,
        {
            let session = session_id.to_string();
            move || {
                crate::caller::with_channel(Some("acp".into()), || {
                    crate::owner::turn_remote_ids(
                        &worker,
                        &prompt_for_turn,
                        caller,
                        None,
                        Some(session),
                    )
                })
            }
        },
        crate::runtime::RuntimeError::Message,
    ) {
        Ok(reply) => {
            caller::record_turn(&runtime.home, text.trim(), &reply);
            let update = json!({
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": {
                    "sessionId": session_id,
                    "update": {
                        "sessionUpdate": "agent_message_chunk",
                        "content": { "type": "text", "text": reply }
                    }
                }
            });
            let mut result = caller::jsonrpc_ok(id, json!({ "stopReason": "end_turn" }));
            result["_meta"] = json!({ "reply": reply, "updates": [update.clone()] });
            let replies = vec![update, result];
            crate::agentjob::store_op(
                &runtime.home,
                &caller_id,
                "acp",
                &op_id,
                &prompt,
                &serde_json::to_string(&replies).unwrap_or_default(),
            );
            replies
        }
        Err(err) => vec![caller::jsonrpc_err(id, -32000, &err.to_string())],
    }
}

fn require_session(runtime: &Runtime, session_id: &str) -> Result<(), String> {
    if session_id.is_empty() {
        return Err("sessionId is required".into());
    }
    if !caller::safe_id(session_id) {
        return Err(format!("session {session_id} was not found"));
    }
    let path = runtime
        .home
        .mind_dir()
        .join("acp")
        .join(format!("{session_id}.json"));
    let raw =
        fs::read_to_string(&path).map_err(|_| format!("session {session_id} was not found"))?;
    let record: Value = serde_json::from_str(&raw).unwrap_or(json!({}));
    if session_visible(&record) {
        Ok(())
    } else {
        Err(format!("session {session_id} was not found"))
    }
}

fn handover_offer(runtime: &Runtime, id: Value, params: &Value) -> Vec<Value> {
    let recipient = params
        .get("to_actor")
        .or_else(|| params.get("recipient"))
        .and_then(|value| value.as_str())
        .unwrap_or("");
    if recipient.is_empty() {
        return vec![caller::jsonrpc_err(id, -32602, "recipient is required")];
    }
    match crate::agentjob::protocol_execute(
        runtime,
        crate::context::Origin::Acp,
        "handover.offer",
        Some(recipient),
        None,
    ) {
        Ok(output) => vec![caller::jsonrpc_ok(
            id,
            serde_json::from_str(&output).unwrap_or(json!({ "output": output })),
        )],
        Err(err) => vec![caller::jsonrpc_err(id, -32003, &err)],
    }
}

fn handover_accept(runtime: &Runtime, id: Value, params: &Value) -> Vec<Value> {
    let handover_id = params
        .get("handover_id")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    if handover_id.is_empty() {
        return vec![caller::jsonrpc_err(id, -32602, "handover id is required")];
    }
    match crate::agentjob::protocol_execute(
        runtime,
        crate::context::Origin::Acp,
        "handover.accept",
        Some(handover_id),
        None,
    ) {
        Ok(output) => vec![caller::jsonrpc_ok(
            id,
            serde_json::from_str(&output).unwrap_or(json!({ "output": output })),
        )],
        Err(err) => vec![caller::jsonrpc_err(id, -32003, &err)],
    }
}

fn session_visible(record: &Value) -> bool {
    let Some(name) = caller::current_caller() else {
        return true;
    };
    record
        .get("caller")
        .and_then(|value| value.as_str())
        .is_some_and(|caller| caller == name)
}
