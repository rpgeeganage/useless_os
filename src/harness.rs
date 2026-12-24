use crate::runtime::{Runtime, RuntimeError};
use rig::message::ToolName;
use rig::providers::openai::wire::{OpenAIConfig, LLAMACPP};
use rig::providers::openai::OpenAI;
use rig::tool::{DynamicTool, ToolExecutionError, ToolOutput};
use rig::AgentBuilder;
use serde_json::json;

const MAX_TURNS: usize = 16;
const REMOTE_NATIVE_TOOL_LIMIT: usize = 128;

pub fn turn(runtime: &Runtime, system: &str, prompt: &str) -> Result<String, RuntimeError> {
    let bundle = runtime.current_bundle()?;
    let runtime = runtime.clone();
    let system = system.to_string();
    let prompt = prompt.to_string();
    let driver = if crate::provider::active_mode(&runtime.home, &bundle) == "remote" {
        "openai".into()
    } else {
        bundle.llm.driver.clone()
    };
    let pinned = crate::provider::snapshot(&runtime.home);
    let model_name = crate::provider::model_name(&runtime.home, &bundle);
    let max_tokens = bundle.llm.runtime.max_tokens as u64;
    let actor = crate::rights::actor_for(
        &runtime.home,
        runtime.context.remote_body(),
        runtime.remote_mind(),
    );
    let actions =
        crate::rights::advertised(&runtime.home, &bundle.policy, actor, runtime.context.origin);
    let handle = std::thread::spawn(move || {
        let _pin = crate::provider::pin_snapshot(&runtime.home, pinned);
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(|err| RuntimeError::Message(err.to_string()))?;
        rt.block_on(run_turn(
            runtime, driver, model_name, max_tokens, actions, system, prompt,
        ))
    });
    handle
        .join()
        .map_err(|_| RuntimeError::Message("the mind loop stopped".into()))?
}

async fn run_turn(
    runtime: Runtime,
    driver: String,
    model_name: String,
    max_tokens: u64,
    actions: Vec<String>,
    system: String,
    prompt: String,
) -> Result<String, RuntimeError> {
    let native = body_tools(runtime.clone(), &actions)?;
    let reply = if driver == "llama.cpp" {
        let url = llama_base(&runtime)?;
        let client: OpenAI = OpenAIConfig::with_key(&LLAMACPP, "local")
            .with_base_url(url)
            .client();
        prompt_agent(client.chat("local"), system, prompt, max_tokens, native).await?
    } else if driver == "openai" {
        let bundle = runtime.current_bundle()?;
        crate::provider::remote_ready(&runtime.home, &bundle).map_err(RuntimeError::Message)?;
        let key = crate::llm::frontier_key(Some(&runtime.home)).unwrap_or_else(|| "local".into());
        let base = crate::provider::endpoint(&runtime.home, &bundle);
        let model = if model_name.trim().is_empty() {
            crate::provider::model_name(&runtime.home, &bundle)
        } else {
            model_name
        };
        let (system, tools) = remote_tools(runtime.clone(), &actions, native, system)?;
        let client: OpenAI = OpenAIConfig::new(key).with_base_url(base).client();
        prompt_agent(
            client.chat(model),
            system,
            prompt,
            max_tokens.max(1024),
            tools,
        )
        .await?
    } else {
        return Err(RuntimeError::Message(format!(
            "Rig cannot run the {driver} driver"
        )));
    };
    Ok(reply)
}

async fn prompt_agent<M>(
    model: M,
    system: String,
    prompt: String,
    max_tokens: u64,
    tools: Vec<DynamicTool>,
) -> Result<String, RuntimeError>
where
    M: Into<rig::DynModel<rig::operation::Completion>> + 'static,
{
    let agent = AgentBuilder::new(model)
        .preamble(system)
        .max_tokens(max_tokens)
        .default_max_turns(MAX_TURNS)
        .dynamic_tools(tools)
        .build();
    let response = agent
        .prompt(prompt)
        .max_turns(MAX_TURNS)
        .await
        .map_err(|err| RuntimeError::Message(err.to_string()))?;
    Ok(response.output())
}

fn remote_tools(
    runtime: Runtime,
    actions: &[String],
    native: Vec<DynamicTool>,
    system: String,
) -> Result<(String, Vec<DynamicTool>), RuntimeError> {
    if native.len() <= REMOTE_NATIVE_TOOL_LIMIT {
        return Ok((system, native));
    }
    let system = format!(
        "{system}\nThis provider accepts at most {REMOTE_NATIVE_TOOL_LIMIT} native tools. Call the body tool. Set action to an allowed action name. Add target and text when the action needs them."
    );
    Ok((system, vec![dispatch_tool(runtime, actions)?]))
}

pub fn resolve_action(requested: &str, allowed: &[String]) -> Option<String> {
    let requested = requested.trim();
    if requested.is_empty() || requested == "reply" || requested == "mind.ask" {
        return None;
    }
    if allowed
        .iter()
        .any(|item| item == requested && item != "reply" && item != "mind.ask")
    {
        return Some(requested.to_string());
    }
    let dotted = requested.replace('_', ".");
    if allowed
        .iter()
        .any(|item| item == &dotted && item != "reply" && item != "mind.ask")
    {
        return Some(dotted);
    }
    None
}

fn dispatch_tool(runtime: Runtime, actions: &[String]) -> Result<DynamicTool, RuntimeError> {
    let allowed: Vec<String> = actions
        .iter()
        .filter(|action| *action != "reply" && *action != "mind.ask")
        .cloned()
        .collect();
    let tool = DynamicTool::new(
        ToolName::new("body").map_err(|err| RuntimeError::Message(err.to_string()))?,
        "Ask the body for one allowed action. Policy decides whether it runs.",
        json!({
            "type": "object",
            "properties": {
                "action": { "type": "string", "description": "Allowed body action, such as disk.read" },
                "target": { "type": "string", "description": "Optional path, name, or identifier" },
                "text": { "type": "string", "description": "Optional text or JSON for this action" }
            },
            "required": ["action"]
        }),
        move |args| {
            let runtime = runtime.clone();
            let allowed = allowed.clone();
            Box::pin(async move {
                let requested = args
                    .get("action")
                    .and_then(|value| value.as_str())
                    .unwrap_or("");
                let Some(action_name) = resolve_action(requested, &allowed) else {
                    return Err(ToolExecutionError::refused(
                        "that action is not available".to_string(),
                    ));
                };
                let target = args.get("target").and_then(|value| value.as_str());
                let text = args.get("text").and_then(|value| value.as_str());
                match runtime.execute(&action_name, target, text) {
                    Ok(output) => Ok(ToolOutput::text(crate::mind::cap_observation(&output))),
                    Err(err) => Err(ToolExecutionError::refused(err.to_string())),
                }
            })
        },
    );
    Ok(tool)
}

fn body_tools(runtime: Runtime, actions: &[String]) -> Result<Vec<DynamicTool>, RuntimeError> {
    let mut tools = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for action in actions {
        if action == "reply" || action == "mind.ask" {
            continue;
        }
        let name = tool_name(action);
        if !seen.insert(name.clone()) {
            return Err(RuntimeError::Message(format!(
                "duplicate mapped tool name {name}"
            )));
        }
        let action_name = action.clone();
        let runtime = runtime.clone();
        let schema = tool_schema(action);
        let tool = DynamicTool::new(
            ToolName::new(name).map_err(|err| RuntimeError::Message(err.to_string()))?,
            format!("Ask the body for {action}. Policy decides whether it runs."),
            schema,
            move |args| {
                let runtime = runtime.clone();
                let action_name = action_name.clone();
                Box::pin(async move {
                    let target = args.get("target").and_then(|value| value.as_str());
                    let text = args.get("text").and_then(|value| value.as_str());
                    match runtime.execute(&action_name, target, text) {
                        Ok(output) => Ok(ToolOutput::text(crate::mind::cap_observation(&output))),
                        Err(err) => Err(ToolExecutionError::refused(err.to_string())),
                    }
                })
            },
        );
        tools.push(tool);
    }
    Ok(tools)
}

pub fn tool_name(action: &str) -> String {
    action.replace('.', "_")
}

pub fn tool_schema(action: &str) -> serde_json::Value {
    match action {
        "self.read" | "prompt.read" | "llm.read" | "llm.probe" | "skill.list" | "dir.pwd"
        | "health.read" | "time.read" | "capacity.read" | "net.status" | "net.conn"
        | "svc.list" | "user.list" | "proc.list" | "secret.status" | "guest.list"
        | "flipper.list" | "flipper.status" | "flipper.nfc.read" | "usb.list" | "event.list"
        | "cam.list" | "screen.snap" | "audio.list" | "clip.read" | "world.backup"
        | "remind.list" | "patrol.read" | "media.list" | "watch.read" | "calendar.list"
        | "mail.status" | "mail.list" | "wifi.list" | "wifi.status" | "crypt.enable"
        | "crypt.status" | "crypt.unlock" | "auth.enable" | "auth.status" | "caller.list"
        | "peer.list" | "peer.scan" | "value.report" => schema_none(),
        "llm.configure" => schema_text(
            true,
            "JSON with mode, endpoint, and model. Never include a key.",
        ),
        "mind.ask" | "mind.enhance" | "speech.speak" | "speech.listen" | "clip.write" => {
            schema_text(true, "Text for this action")
        }
        "file.read" | "file.stat" | "file.delete" | "skill.read" | "dir.chdir" | "dir.make"
        | "dir.delete" | "file.find" | "pkg.search" | "pkg.install" | "svc.status"
        | "guest.kill" | "media.show" | "audio.play" | "world.find" | "world.forget"
        | "remind.cancel" | "memory.find" | "memory.forget" | "calendar.cancel" | "mail.read"
        | "mail.delete" | "wifi.join" | "caller.add" | "caller.revoke" | "peer.ping"
        | "peer.status" => schema_target(true, "Required path, name, or identifier"),
        "dir.list" | "disk.read" | "sys.log" | "log.read" | "flipper.storage" | "cam.snap"
        | "world.read" | "memory.read" => schema_target(false, "Optional path, name, or count"),
        "file.write" => schema_target_text(
            true,
            true,
            "Relative workspace path for a new report",
            "Exact file contents to write",
        ),
        "file.append" | "guest.spawn" | "guest.build" | "guest.tell" | "world.write"
        | "memory.write" | "gap.record" | "file.copy" | "file.move" | "dir.copy" | "file.pack"
        | "peer.add" | "peer.login" | "peer.tell" => schema_target_text(
            true,
            true,
            "Required target for this action",
            "Required text for this action",
        ),
        "file.download" | "file.unpack" | "net.fetch" | "browse.open" | "secret.ask"
        | "remind.set" | "calendar.add" | "mail.send" | "code.run" => schema_target_text(
            true,
            false,
            "Required target for this action",
            "Optional text for this action",
        ),
        "observe.read" | "observe.eval" | "job.replay" | "receipt.read" | "question.read"
        | "question.cancel" | "handover.accept" | "statement.poll" => json!({
            "type": "object",
            "properties": {
                "target": { "type": "string", "description": "Scoped run, question, receipt, handover, or statement id" },
                "text": { "type": "string", "description": "Optional page, cursor, or amendment JSON" }
            },
            "required": ["target"]
        }),
        "run.compare" | "question.ask" | "job.apply" | "handover.offer" | "statement.open" => {
            json!({
                "type": "object",
                "properties": {
                    "target": { "type": "string", "description": "Reference run, question, preview, recipient, or statement id" },
                    "text": { "type": "string", "description": "Candidate run, question JSON, preview bytes, or statement JSON" }
                },
                "required": ["target"]
            })
        }
        "watch.status" | "boot.recovery" => schema_none(),
        "watch.bind" | "watch.revoke" | "bind.arrive" | "job.decision" | "guest.summary" => {
            schema_target(true, "Required watch, alias, decision, or guest id")
        }
        "watch.set" | "job.classify" | "guest.replace" => {
            schema_target(false, "Optional guest, run, or rollback name")
        }
        "flipper.hid" | "job.preview" | "fixture.save" | "mind.audition" | "fact.choose" => {
            schema_text(true, "Required text or JSON for this action")
        }
        "capacity.survive" | "job.compat" | "upgrade.rank" => {
            schema_text(false, "Optional JSON for this action")
        }
        "media.copy_in" | "media.copy_out" | "secret.store" | "flipper.gpio"
        | "flipper.nfc.write" | "script.run" | "code.write" | "mail.setup" | "bind.ack"
        | "job.submit" | "statement.apply" | "batch.ask" => schema_target_text(
            true,
            true,
            "Required target for this action",
            "Required text for this action",
        ),
        "flipper.ir" | "flipper.subghz" | "flipper.console" | "bind.register" | "support.ask" => {
            schema_target_text(
                true,
                false,
                "Required target for this action",
                "Optional text for this action",
            )
        }
        "watch.rehearse" => schema_target(true, "Watch id, such as import.v1"),
        _ => schema_target_text(
            false,
            false,
            "Action target, such as a path, URL, or name",
            "Action text, such as file contents or a destination",
        ),
    }
}

fn schema_none() -> serde_json::Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

fn schema_text(required: bool, description: &str) -> serde_json::Value {
    json!({
        "type": "object",
        "properties": {
            "text": { "type": "string", "description": description }
        },
        "required": if required { json!(["text"]) } else { json!([]) }
    })
}

fn schema_target(required: bool, description: &str) -> serde_json::Value {
    json!({
        "type": "object",
        "properties": {
            "target": { "type": "string", "description": description }
        },
        "required": if required { json!(["target"]) } else { json!([]) }
    })
}

fn schema_target_text(
    target_required: bool,
    text_required: bool,
    target_description: &str,
    text_description: &str,
) -> serde_json::Value {
    let mut required = Vec::new();
    if target_required {
        required.push("target");
    }
    if text_required {
        required.push("text");
    }
    json!({
        "type": "object",
        "properties": {
            "target": { "type": "string", "description": target_description },
            "text": { "type": "string", "description": text_description }
        },
        "required": required
    })
}

fn llama_base(runtime: &Runtime) -> Result<String, RuntimeError> {
    if let Ok(url) = std::env::var("USELESS_LLAMA_URL") {
        if !url.trim().is_empty() {
            return Ok(normalize_base(&url));
        }
    }
    let raw = std::fs::read_to_string(runtime.home.llama_url_path())
        .map_err(|_| RuntimeError::Message("the local model server is not running".into()))?;
    Ok(normalize_base(raw.trim()))
}

fn normalize_base(url: &str) -> String {
    let url = url.trim().trim_end_matches('/');
    if url.ends_with("/v1") {
        url.to_string()
    } else {
        format!("{url}/v1")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_body_actions_to_tool_names() {
        assert_eq!(tool_name("file.copy"), "file_copy");
        assert_eq!(tool_name("browse.open"), "browse_open");
        assert_eq!(tool_name("flipper.nfc.read"), "flipper_nfc_read");
        assert_eq!(tool_name("file.download"), "file_download");
        assert_eq!(tool_name("dir.copy"), "dir_copy");
    }

    #[test]
    fn maps_dispatch_names_back_to_allowed_actions() {
        let allowed = vec!["disk.read".into(), "flipper.nfc.read".into()];
        assert_eq!(
            resolve_action("disk.read", &allowed).as_deref(),
            Some("disk.read")
        );
        assert_eq!(
            resolve_action("disk_read", &allowed).as_deref(),
            Some("disk.read")
        );
        assert_eq!(
            resolve_action("flipper_nfc_read", &allowed).as_deref(),
            Some("flipper.nfc.read")
        );
        assert!(resolve_action("pkg.install", &allowed).is_none());
        assert!(resolve_action("mind.ask", &allowed).is_none());
    }

    #[test]
    fn catalog_actions_have_specific_schemas() {
        let generic = tool_schema("not.a.real.action");
        let policy: serde_json::Value =
            serde_json::from_str(include_str!("../trusted/policy.json")).unwrap();
        for action in policy["actions"].as_array().unwrap() {
            let name = action.as_str().unwrap();
            assert_ne!(
                tool_schema(name),
                generic,
                "{name} still uses the generic schema"
            );
        }
        let batch = tool_schema("batch.ask");
        let required = batch["required"].as_array().unwrap();
        assert!(required.iter().any(|item| item == "target"));
        assert!(required.iter().any(|item| item == "text"));
    }
}
