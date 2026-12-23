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
        let replies = handle_line(&runtime, &line);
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
        "initialize" => vec![caller::jsonrpc_ok(id, initialize())],
        "authenticate" => vec![caller::jsonrpc_ok(id, json!({}))],
        "session/new" => vec![caller::jsonrpc_ok(id, new_session(runtime))],
        "session/prompt" => prompt(runtime, id, &params),
        "session/cancel" => vec![caller::jsonrpc_ok(id, json!({}))],
        _ => vec![caller::jsonrpc_err(id, -32601, "method not found")],
    }
}

fn initialize() -> Value {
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
        "authMethods": []
    })
}

fn new_session(runtime: &Runtime) -> Value {
    let session_id = caller::new_id("sess");
    let dir = runtime.home.mind_dir().join("acp");
    let _ = fs::create_dir_all(&dir);
    let _ = fs::write(dir.join(format!("{session_id}.json")), b"{}\n");
    json!({ "sessionId": session_id })
}

fn prompt(runtime: &Runtime, id: Value, params: &Value) -> Vec<Value> {
    let session_id = params
        .get("sessionId")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    if session_id.is_empty() {
        return vec![caller::jsonrpc_err(id, -32602, "sessionId is required")];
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
    match crate::secret::run_turn(
        &runtime.home,
        move || crate::owner::turn(&worker, &prompt),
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
            vec![update, result]
        }
        Err(err) => vec![caller::jsonrpc_err(id, -32000, &err.to_string())],
    }
}
