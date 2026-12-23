use crate::runtime::{Runtime, RuntimeError};
use rig::message::ToolName;
use rig::providers::openai::wire::{OpenAIConfig, LLAMACPP};
use rig::providers::openai::OpenAI;
use rig::tool::{DynamicTool, ToolExecutionError, ToolOutput};
use rig::AgentBuilder;
use serde_json::json;

const MAX_TURNS: usize = 10;

pub fn turn(runtime: &Runtime, system: &str, prompt: &str) -> Result<String, RuntimeError> {
    let bundle = runtime.current_bundle()?;
    let runtime = runtime.clone();
    let system = system.to_string();
    let prompt = prompt.to_string();
    let driver = bundle.llm.driver.clone();
    let model_name = bundle.llm.model.name.clone();
    let max_tokens = bundle.llm.runtime.max_tokens as u64;
    let actor = crate::rights::actor_for(
        &runtime.home,
        runtime.context.remote_body(),
        runtime.remote_mind(),
    );
    let actions =
        crate::rights::advertised(&runtime.home, &bundle.policy, actor, runtime.context.origin);
    let handle = std::thread::spawn(move || {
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
    let tools = body_tools(runtime.clone(), &actions)?;
    let reply = if driver == "llama.cpp" {
        let url = llama_base(&runtime)?;
        let client: OpenAI = OpenAIConfig::with_key(&LLAMACPP, "local")
            .with_base_url(url)
            .client();
        prompt_agent(client.chat("local"), system, prompt, max_tokens, tools).await?
    } else if driver == "openai" {
        let key = crate::llm::frontier_key(Some(&runtime.home)).unwrap_or_default();
        if key.trim().is_empty() {
            return Err(RuntimeError::Message(
                "frontier driver key is not configured".into(),
            ));
        }
        let base = std::env::var("USELESS_FRONTIER_URL")
            .unwrap_or_else(|_| "https://api.openai.com/v1".into());
        let model = if model_name.trim().is_empty() {
            std::env::var("USELESS_FRONTIER_MODEL").unwrap_or_else(|_| "gpt-4.1-mini".into())
        } else {
            model_name
        };
        let client: OpenAI = OpenAIConfig::new(key).with_base_url(base).client();
        prompt_agent(client.chat(model), system, prompt, max_tokens, tools).await?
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
        "file.read" | "file.stat" | "skill.read" | "dir.list" | "dir.pwd" => json!({
            "type": "object",
            "properties": {
                "target": { "type": "string", "description": "Relative path or catalog name required by this action" }
            },
            "required": if action == "dir.pwd" { json!([]) } else { json!(["target"]) }
        }),
        "file.write" => json!({
            "type": "object",
            "properties": {
                "target": { "type": "string", "description": "Relative workspace path for a new report" },
                "text": { "type": "string", "description": "Exact file contents to write" }
            },
            "required": ["target", "text"]
        }),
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
        _ => json!({
            "type": "object",
            "properties": {
                "target": { "type": "string", "description": "Action target, such as a path, URL, or name" },
                "text": { "type": "string", "description": "Action text, such as file contents or a destination" }
            }
        }),
    }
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
}
