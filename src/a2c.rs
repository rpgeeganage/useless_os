use crate::caller;
use crate::runtime::Runtime;
use serde_json::{json, Value};

const PROTOCOL: &str = "0.2.0";

pub fn tools(runtime: &Runtime) -> Value {
    let bundle = match runtime.current_bundle() {
        Ok(bundle) => bundle,
        Err(err) => return json!({ "error": err.to_string() }),
    };
    let tools = crate::rights::advertised(
        &runtime.home,
        &bundle.policy,
        crate::rights::Actor::RemoteBody,
        crate::context::Origin::A2c,
    )
    .into_iter()
    .map(|name| {
        json!({
            "name": name,
            "description": tool_help(&name),
            "args_schema": crate::harness::tool_schema(&name),
            "output": "string",
            "effect": effect_of(&name),
            "retry": retry_of(&name),
            "reason_codes": ["TOOL_NOT_FOUND", "PERMISSION_DENIED"]
        })
    })
    .collect::<Vec<_>>();
    json!({
        "protocol_version": PROTOCOL,
        "role": "body",
        "tools": tools,
        "client_info": { "name": "useless-os", "version": env!("CARGO_PKG_VERSION") }
    })
}

pub fn handle(runtime: &Runtime, body: &str) -> Value {
    let parsed: Value = match serde_json::from_str(body) {
        Ok(value) => value,
        Err(_) => {
            return error(1, "INVALID_MESSAGE", "message is not JSON");
        }
    };
    let kind = parsed
        .get("type")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let seq = parsed
        .get("seq")
        .and_then(|value| value.as_u64())
        .unwrap_or(1);
    match kind {
        "HANDSHAKE" => handshake(runtime, &parsed, seq),
        "ACTION" => action(runtime, &parsed, seq),
        "GOODBYE" | "CANCEL" => json!({
            "type": "GOODBYE",
            "seq": seq + 1,
            "session_id": parsed.get("session_id").cloned().unwrap_or(json!("")),
            "reason": "body closed the request"
        }),
        _ => error(seq + 1, "INVALID_MESSAGE", "unsupported A2C message"),
    }
}

fn handshake(runtime: &Runtime, parsed: &Value, seq: u64) -> Value {
    let session_id = parsed
        .get("session_id")
        .and_then(|value| value.as_str())
        .map(|value| value.to_string())
        .unwrap_or_else(|| caller::new_id("a2c"));
    let advertised = tools(runtime);
    json!({
        "type": "HANDSHAKE_ACK",
        "seq": seq.max(1),
        "session_id": session_id,
        "protocol_version": PROTOCOL,
        "role": "body",
        "device_id": device_id(runtime),
        "mode": "daemon",
        "yolo_mode": false,
        "tools": advertised.get("tools").cloned().unwrap_or(json!([])),
        "client_info": { "name": "useless-os", "version": env!("CARGO_PKG_VERSION") },
        "capabilities": {
            "streaming": false,
            "cancellation": false,
            "multi_tool": false
        },
        "deployment": runtime.current_bundle().ok().map(|item| crate::provider::active_mode(&runtime.home, &item)),
        "reasoning": runtime.current_bundle().ok().map(|item| crate::provider::status(&runtime.home, &item)["reasoning"].clone()),
        "direct_actions": advertised.get("tools").and_then(|value| value.as_array()).map(|tools| {
            tools.iter().filter_map(|tool| tool.get("name").cloned()).collect::<Vec<_>>()
        })
    })
}

fn action(runtime: &Runtime, parsed: &Value, seq: u64) -> Value {
    let session_id = parsed
        .get("session_id")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let tool_call_id = parsed
        .get("tool_call_id")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let tool = parsed
        .get("tool")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let args = parsed.get("args").cloned().unwrap_or(json!({}));
    if tool.is_empty() || tool == "shell" {
        return tool_error(
            seq + 1,
            session_id,
            tool_call_id,
            "TOOL_NOT_FOUND",
            "this body does not expose a shell",
        );
    }
    let target = args.get("target").and_then(|value| value.as_str());
    let text = args
        .get("text")
        .and_then(|value| value.as_str())
        .or_else(|| args.get("command").and_then(|value| value.as_str()));
    let caller_id = caller::current_caller().unwrap_or_else(|| "owner".into());
    let durable_id = parsed
        .get("durable_id")
        .and_then(|value| value.as_str())
        .or_else(|| args.get("durable_id").and_then(|value| value.as_str()));
    let op_id = crate::agentjob::a2c_op_id(session_id, tool_call_id, durable_id);
    let payload = if tool == "secret.store" || tool == "secret.ask" {
        format!("{tool}|{}", target.unwrap_or(""))
    } else {
        format!("{tool}|{}|{}", target.unwrap_or(""), text.unwrap_or(""))
    };
    match runtime.current_bundle() {
        Ok(bundle) if caller::allows(&bundle.policy, tool) => {}
        _ => {
            return tool_error(
                seq + 1,
                session_id,
                tool_call_id,
                "TOOL_NOT_FOUND",
                &format!("{tool} is not available to a remote caller"),
            );
        }
    }
    if let Some(stored) = crate::agentjob::recall_a2c(
        &runtime.home,
        &caller_id,
        session_id,
        tool_call_id,
        durable_id,
        &payload,
    ) {
        if stored.contains("\"state\":\"conflict\"") {
            return tool_error(
                seq + 1,
                session_id,
                tool_call_id,
                "PERMISSION_DENIED",
                "operation id reused with a changed payload",
            );
        }
        if stored.contains("\"state\":\"unknown\"") {
            return tool_error(
                seq + 1,
                session_id,
                tool_call_id,
                "PERMISSION_DENIED",
                "operation outcome is unknown",
            );
        }
        return json!({
            "type": "TOOL_RESULT",
            "seq": seq + 1,
            "session_id": session_id,
            "tool_call_id": tool_call_id,
            "status": "success",
            "output": stored
        });
    }
    if crate::agentjob::claim_op(&runtime.home, &caller_id, "a2c", &op_id, &payload).is_err() {
        if let Some(stored) = crate::agentjob::recall_a2c(
            &runtime.home,
            &caller_id,
            session_id,
            tool_call_id,
            durable_id,
            &payload,
        ) {
            if stored.contains("\"state\":\"conflict\"") {
                return tool_error(
                    seq + 1,
                    session_id,
                    tool_call_id,
                    "PERMISSION_DENIED",
                    "operation id reused with a changed payload",
                );
            }
            if stored.contains("\"state\":\"unknown\"") {
                return tool_error(
                    seq + 1,
                    session_id,
                    tool_call_id,
                    "PERMISSION_DENIED",
                    "operation outcome is unknown",
                );
            }
            return json!({
                "type": "TOOL_RESULT",
                "seq": seq + 1,
                "session_id": session_id,
                "tool_call_id": tool_call_id,
                "status": "success",
                "output": stored
            });
        }
        return tool_error(
            seq + 1,
            session_id,
            tool_call_id,
            "PERMISSION_DENIED",
            "operation outcome is unknown",
        );
    }
    let task_id = parsed
        .get("task_id")
        .and_then(|value| value.as_str())
        .or_else(|| args.get("task_id").and_then(|value| value.as_str()))
        .filter(|value| !value.is_empty())
        .map(|value| value.to_string());
    let scoped = runtime.for_request(runtime.context.clone().with_ids(
        task_id,
        if session_id.is_empty() {
            None
        } else {
            Some(session_id.to_string())
        },
    ));
    match caller::execute(&scoped, tool, target, text) {
        Ok(output) => {
            crate::agentjob::store_a2c(
                &runtime.home,
                &caller_id,
                session_id,
                tool_call_id,
                durable_id,
                &payload,
                &output,
            );
            json!({
                "type": "TOOL_RESULT",
                "seq": seq + 1,
                "session_id": session_id,
                "tool_call_id": tool_call_id,
                "status": "success",
                "output": output
            })
        }
        Err(err) => {
            let code = if err.contains("not available") {
                "TOOL_NOT_FOUND"
            } else {
                "PERMISSION_DENIED"
            };
            tool_error(seq + 1, session_id, tool_call_id, code, &err)
        }
    }
}

fn effect_of(name: &str) -> &'static str {
    if name.starts_with("file.write")
        || name.starts_with("file.append")
        || name.starts_with("file.delete")
        || name.contains("join")
        || name.contains("store")
    {
        "write"
    } else {
        "read"
    }
}

fn retry_of(name: &str) -> &'static str {
    if effect_of(name) == "write" {
        "do not retry without a durable id after an unknown outcome"
    } else {
        "safe to retry with the same session and call id"
    }
}

fn tool_help(name: &str) -> String {
    match name {
        "wifi.list" => "List Wi-Fi networks. There is no shell.".into(),
        "wifi.join" => "Join a Wi-Fi network named in target.".into(),
        "wifi.status" => "Report Wi-Fi manager, current network, and whether a passphrase is stored.".into(),
        "mail.setup" => "Store SMTP host in target and user plus from address in text.".into(),
        "mail.status" => "Report SMTP host, user, and from address. The password is never returned.".into(),
        "secret.store" => "Store a wifi or smtp secret from a remote agent. The value is never returned.".into(),
        "secret.status" => "Report which secrets are stored. Values are never returned.".into(),
        "watch.rehearse" => "Rehearse the import.v1 watch with target import.v1. Returns simulated JSON. There is no live watch.".into(),
        "disk.read" => "Read filesystem free space. Optional target is a folder. There is no shell.".into(),
        "file.write" => "Write target with the exact text. A named caller writes only its workspace.".into(),
        "file.read" => "Read a workspace file named in target.".into(),
        "llm.read" => "Read redacted provider status. The key is never returned.".into(),
        "llm.configure" => "Set mode, endpoint, and model in text JSON. Named callers are refused.".into(),
        "llm.probe" => "Probe the configured provider. Readiness is not job success.".into(),
        other => format!("Typed Useless OS body action {other}. There is no shell."),
    }
}

fn device_id(runtime: &Runtime) -> String {
    runtime
        .home
        .load_config()
        .map(|config| config.owner_pub.chars().take(16).collect())
        .unwrap_or_else(|_| "useless-os".into())
}

fn tool_error(seq: u64, session_id: &str, tool_call_id: &str, code: &str, message: &str) -> Value {
    json!({
        "type": "TOOL_RESULT",
        "seq": seq,
        "session_id": session_id,
        "tool_call_id": tool_call_id,
        "status": "error",
        "error": { "code": code, "message": message }
    })
}

fn error(seq: u64, code: &str, message: &str) -> Value {
    json!({
        "type": "ERROR",
        "seq": seq,
        "code": code,
        "message": message,
        "recoverable": false
    })
}
