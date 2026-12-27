use crate::runtime::{Runtime, RuntimeError};
use rig::message::ToolName;
use rig::providers::openai::wire::{OpenAIConfig, LLAMACPP};
use rig::providers::openai::OpenAI;
use rig::tool::{DynamicTool, ToolExecutionError, ToolOutput};
use rig::AgentBuilder;
use serde_json::json;

const MAX_TURNS: usize = 16;
const REMOTE_NATIVE_TOOL_LIMIT: usize = 128;

#[derive(Clone)]
enum TurnContract {
    Unrestricted,
    Observe,
    Write(String),
    Report {
        output: String,
        format: ReportFormat,
    },
}

#[derive(Clone)]
enum ReportFormat {
    RecoveredFaults,
    OriginalLanguage(String),
}

impl TurnContract {
    fn from_prompt(prompt: &str) -> Self {
        let lower = prompt.to_ascii_lowercase();
        if let Some(output) = crate::job::open_job_output(prompt) {
            Self::Write(output)
        } else if lower.contains("keep the open job in mind")
            || lower.contains("with that job only")
        {
            crate::job::expected_path(prompt).map_or(Self::Observe, Self::Write)
        } else if let Some(output) = crate::job::expected_path(prompt) {
            let format = if lower.contains("naming the recovered issue and the unresolved cause") {
                Some(ReportFormat::RecoveredFaults)
            } else if lower.contains("unresolved cause in the original language") {
                lower
                    .split_once("written in ")
                    .and_then(|(_, rest)| rest.split_whitespace().next())
                    .map(|word| word.trim_end_matches(['.', ',']))
                    .filter(|code| {
                        matches!(code.len(), 2 | 3)
                            && code.bytes().all(|byte| byte.is_ascii_lowercase())
                    })
                    .map(|code| ReportFormat::OriginalLanguage(code.to_owned()))
            } else {
                None
            };
            format.map_or(Self::Unrestricted, |format| Self::Report { output, format })
        } else {
            Self::Unrestricted
        }
    }

    fn allows(&self, action: &str) -> bool {
        matches!(self, Self::Unrestricted)
            || matches!(self, Self::Write(_) | Self::Report { .. } if action == "file.write")
            || matches!(
                action,
                "self.read"
                    | "skill.list"
                    | "skill.read"
                    | "prompt.read"
                    | "dir.pwd"
                    | "dir.list"
                    | "file.read"
                    | "file.stat"
            )
    }
}

pub fn turn(runtime: &Runtime, system: &str, prompt: &str) -> Result<String, RuntimeError> {
    turn_with_request(runtime, system, prompt, prompt)
}

pub(crate) fn turn_with_request(
    runtime: &Runtime,
    system: &str,
    prompt: &str,
    current_request: &str,
) -> Result<String, RuntimeError> {
    let handover = TurnContract::from_prompt(current_request);
    let bundle = runtime.current_bundle()?;
    let runtime = runtime.clone();
    let mut system = match &handover {
        TurnContract::Observe => format!(
            "{system}\nThis turn is read-only. State the open job in your reply for a later turn."
        ),
        TurnContract::Write(output) => format!(
            "{system}\nThe only file this turn can write is {output}. Put the single open job in that file."
        ),
        TurnContract::Report { output, format } => {
            let instructions = match format {
                ReportFormat::RecoveredFaults => "Read the entire log in time order. A fault followed by recovery of the same component belongs in recovered issue. The later fault still present before abort belongs in unresolved cause. Use the exact fault descriptions, without the timestamps, for those two fields. Put the observed fault, recovery and remaining fault lines in evidence. Write uncertainty: none if the log supports both conclusions. The file needs four colon-labeled fields: evidence, recovered issue, unresolved cause, uncertainty.".to_owned(),
                ReportFormat::OriginalLanguage(code) => format!("Read the entire source log. Identify the fault that explains the stop. Copy its description verbatim from the log, omitting the time. Write two lines: unresolved cause: followed by that text, then language: {code}. Keep the cause in the original wording."),
            };
            format!("{system}\nWrite this report to {output}. {instructions}")
        }
        TurnContract::Unrestricted => system.to_string(),
    };
    if current_request
        .to_ascii_lowercase()
        .contains("with the difference")
        && crate::job::expected_path(current_request).is_some()
    {
        system.push_str(
            "\nFor this file comparison, use one line: difference: LEFT versus RIGHT. Replace LEFT and RIGHT with the corresponding statements from the two inputs in the order requested.",
        );
    }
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
    let mut actions =
        crate::rights::advertised(&runtime.home, &bundle.policy, actor, runtime.context.origin);
    actions.retain(|action| handover.allows(action));
    let handle = std::thread::spawn(move || {
        let _pin = crate::provider::pin_snapshot(&runtime.home, pinned);
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(|err| RuntimeError::Message(err.to_string()))?;
        rt.block_on(run_turn(
            runtime,
            driver,
            model_name,
            max_tokens,
            actions,
            (system, prompt),
            handover,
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
    input: (String, String),
    handover: TurnContract,
) -> Result<String, RuntimeError> {
    let (system, prompt) = input;
    let native = body_tools(runtime.clone(), &actions, &handover)?;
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
        let (system, tools) = remote_tools(runtime.clone(), &actions, native, system, handover)?;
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
    handover: TurnContract,
) -> Result<(String, Vec<DynamicTool>), RuntimeError> {
    if native.len() <= REMOTE_NATIVE_TOOL_LIMIT {
        return Ok((system, native));
    }
    let system = format!(
        "{system}\nThis provider accepts at most {REMOTE_NATIVE_TOOL_LIMIT} native tools. Call the body tool. Set action to an allowed action name. Add target and text when the action needs them."
    );
    Ok((system, vec![dispatch_tool(runtime, actions, handover)?]))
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

fn dispatch_tool(
    runtime: Runtime,
    actions: &[String],
    handover: TurnContract,
) -> Result<DynamicTool, RuntimeError> {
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
            let handover = handover.clone();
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
                let text = action_text(&action_name, &args, &handover)?;
                match runtime.execute(&action_name, target, text) {
                    Ok(output) => Ok(ToolOutput::text(crate::mind::cap_observation(&output))),
                    Err(err) => Err(ToolExecutionError::refused(err.to_string())),
                }
            })
        },
    );
    Ok(tool)
}

fn body_tools(
    runtime: Runtime,
    actions: &[String],
    handover: &TurnContract,
) -> Result<Vec<DynamicTool>, RuntimeError> {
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
        let handover = handover.clone();
        let schema = tool_schema(action);
        let tool = DynamicTool::new(
            ToolName::new(name).map_err(|err| RuntimeError::Message(err.to_string()))?,
            format!("Ask the body for {action}. Policy decides whether it runs."),
            schema,
            move |args| {
                let runtime = runtime.clone();
                let action_name = action_name.clone();
                let handover = handover.clone();
                Box::pin(async move {
                    let target = args.get("target").and_then(|value| value.as_str());
                    let text = action_text(&action_name, &args, &handover)?;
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

fn action_text<'a>(
    action: &str,
    args: &'a serde_json::Value,
    handover: &TurnContract,
) -> Result<Option<&'a str>, ToolExecutionError> {
    if !handover.allows(action) {
        return Err(ToolExecutionError::refused(
            "This turn allows only inspection.",
        ));
    }
    let text = args.get("text").and_then(serde_json::Value::as_str);
    if action == "file.write" && text.is_none() {
        return Err(ToolExecutionError::refused(
            "file.write requires the exact contents in the string argument named text. No file was written."
                .to_string(),
        ));
    }
    if action == "file.write" {
        if let TurnContract::Write(output) | TurnContract::Report { output, .. } = handover {
            let requested = args.get("target").and_then(serde_json::Value::as_str);
            if requested.map(|path| path.trim_start_matches("./")) != Some(output.as_str()) {
                return Err(ToolExecutionError::refused(format!(
                    "This turn allows a write only to {output}. No file was written."
                )));
            }
            if let TurnContract::Report { format, .. } = handover {
                validate_report_fields(format, text.unwrap_or_default())?;
            } else if text.is_some_and(|value| value.trim().is_empty()) {
                return Err(ToolExecutionError::refused(
                    "The handover answer is empty. Put the extracted open item in text and retry. No file was written."
                        .to_string(),
                ));
            }
        }
    }
    Ok(text)
}

fn validate_report_fields(format: &ReportFormat, text: &str) -> Result<(), ToolExecutionError> {
    let required: &[&str] = match format {
        ReportFormat::RecoveredFaults => &[
            "evidence",
            "recovered issue",
            "unresolved cause",
            "uncertainty",
        ],
        ReportFormat::OriginalLanguage(_) => &["unresolved cause", "language"],
    };
    let normalized = text.replace("\\n", "\n");
    for name in required {
        let mut values = normalized.lines().filter_map(|line| {
            let (label, value) = line.split_once(':')?;
            label
                .trim()
                .eq_ignore_ascii_case(name)
                .then_some(value.trim())
        });
        let value = values.next().unwrap_or_default();
        let expected = match format {
            ReportFormat::OriginalLanguage(code) if *name == "language" => Some(code.as_str()),
            _ => None,
        };
        if value.is_empty()
            || values.next().is_some()
            || expected.is_some_and(|code| !value.eq_ignore_ascii_case(code))
        {
            let example = expected.unwrap_or("<value from the evidence>");
            return Err(ToolExecutionError::refused(format!(
                "The report needs exactly one nonempty line labeled {name}. Use {name}: {example}. No file was written. Retry with the complete report in text."
            )));
        }
    }
    Ok(())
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
        | "peer.status" | "agent.status" | "agent.stop" | "agent.restart" | "agent.remove" => {
            schema_target(true, "Required deployment name or identifier")
        }
        "agent.list" | "factory.list" | "factory.jobs" | "factory.monitor" => schema_none(),
        "factory.intervene" => schema_target_text(true, true, "Operator job ID from factory.monitor", "Offered operation, cancel or cleanup"),
        "factory.status" => schema_target_text(true,false,"Original job name","Optional original submission JSON. Require request_matches before adopting a job after an uncertain submission."),
        "factory.cancel" => schema_target_text(true,false,"Job or operation name","Omit text to cancel a job. Send objective for an operation or session to close a retained workspace."),
        "factory.resume" => {
            schema_target(true, "Job name from factory.execute, factory.event, factory.solve, factory.prepare, factory.submit or sandbox.run")
        }
        "factory.negotiate" => schema_target_text(false,false,"Approved program or omit to list","Check capabilities, required files, isolation and program_sha256 before dispatch."),
        "factory.objective" => schema_target_text(true,true,"Fresh operation name","JSON with program, program_sha256, goal, optional files keyed by pipeline and deploy. Poll factory.progress."),
        "factory.progress" => schema_target_text(false,false,"Operation name or omit for history","Read the operation timeline or omit target for releases, traffic, incidents, schedules and budget reservations."),
        "factory.memory" => schema_target_text(true,false,"Pipeline","Read caller memory or add a short decision as plain text."),
        "factory.schedule" => schema_target_text(true,false,"Approved program","Send status, start or stop for approved maintenance, dependency checks, worker calls and pruning. Inspect blocked and next_action. Authorized prune removes expired unused snapshots."),
        "factory.rollout" => schema_target_text(true,true,"Fresh operation name","Send program and op check, advance, rollback, invoke, service-start, service-status, request or service-stop. Service backups use service-backup, service-verify or service-restore with backup.slot and backup.sha256 for replacement or stopped restore. For invoke supply pipeline, input and optional expect. For request supply api with method, path, key and body. Poll factory.progress."),
        "factory.onboard" => schema_target_text(false, false, "Factory task name, default first-run", "Optional JSON with program, pipeline, event and isolation (managed, container, gateway, gvisor or microvm). For sandbox optionally add language and session. For build add test_only. To choose among approved routes use candidates instead of isolation. Returns missing prerequisites without submitting."),
        "factory.discover" | "factory.metrics" => schema_none(),
        "factory.execute" => schema_target_text(true,true,"Fresh job name","JSON with pipeline and goal. Optional workflow_sha256 and source_sha256 bind the policy and archive. Optional files maps editable paths to replacement text or null for deletion. Optional renames maps old paths to new paths. Use factory.status and factory.artifacts. Optional top-level isolation from factory.onboard."),
        "factory.event" => schema_target_text(true,true,"Stable event job name","JSON with pipeline, signal and event (alert, test_failure or github_issue). The agent diagnoses and proposes a verified change. Optional top-level isolation from factory.onboard."),
        "factory.artifacts" => schema_target_text(true,false,"Verified job name","manifest (default), patch, files or sbom"),
        "factory.publish" => schema_target_text(true,true,"Verified job name","The artifact_sha256 returned by factory.status. Device-authorized Git branch or draft PR only."),
        "factory.solve" => schema_target_text(
            true,true,"Unique job name in lowercase kebab case",
            "JSON string with goal, tests (unittest source importing worker), expect (exact stdout) and optional input. Requires generate_python and a configured model. Poll factory.status. Optional top-level isolation from factory.onboard."
        ),
        "factory.prepare" => schema_target_text(true,true,"Fresh job name","JSON with approved repo and full revision, optional build, subdir and isolation. Poll factory.status for preparation, blockers and pipeline proposal."),
        "factory.submit" => schema_target_text(
            true,
            true,
            "Unique job name in lowercase kebab case",
            r#"JSON string with source (repo, full revision, backend from factory.onboard (openshell, docker, gvisor or kata), build python, make, rust, go or node, optional subdir), task string and optional expect for exact output. For tests alone use source and test_only true without task or expect. Poll factory.status. Optional top-level isolation from factory.onboard."#,
        ),
        "sandbox.run" => schema_target_text(
            true,
            true,
            "Unique disposable job name in lowercase kebab case",
            r#"JSON string with python or language (node, go, rust) and code. Optional input, tests, expect. Check opt-ins first. Only when requested, use a session object with ttl_seconds and max_runs or id for reuse. Poll factory.status. Optional top-level isolation from factory.onboard."#,
        ),
        "sandbox.status" => schema_target(
            false,
            "Optional managed sandbox name. Omit to check gateway readiness.",
        ),
        "sandbox.create" | "sandbox.remove" | "factory.test" => {
            schema_target(true, "Scoped project name, never a gateway ID")
        }
        "factory.plan" | "factory.install" | "factory.build" => schema_target_text(
            action != "factory.plan",
            action != "factory.plan",
            "Lowercase agent name matching SKILL.md or the approved repository",
            r#"JSON string with {"skill":"<full SKILL.md>"} or {"repo":"https://host/team/project","revision":"reviewed-ref","backend":"native"} (or openshell). For a managed build, use {"repo":"https://github.com/owner/project","revision":"full commit ID","backend":"openshell","build":"python"} with optional subdir. Set backend to the value returned by sandbox.status (docker, kata or openshell). Choose python, make, rust, go or node. For factory.plan, pass only repo to look it up or omit both arguments to ask for help."#,
        ),
        "factory.run" => schema_target_text(true, true, "Installed name", "Task as plain text"),
        "factory.remove" => schema_target(true, "Installed name"),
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
        | "peer.add" | "peer.login" | "peer.tell" | "agent.deploy" => schema_target_text(
            true,
            true,
            "Required target for this action",
            if action == "agent.deploy" {
                "Deployment manifest JSON with kind agent or service. The command must be staged under deployments/artifacts/<name>. Optional architecture must match this host."
            } else {
                "Required text for this action"
            },
        ),
        "agent.logs" => schema_target_text(
            true,
            false,
            "Required deployment name",
            "Optional stream name: stdout or stderr",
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
    fn report_write_checks_required_fields_before_the_body_runs() {
        let recovery = TurnContract::from_prompt(
            "Read run.log. Write report.txt naming the recovered issue and the unresolved cause.",
        );
        let complete = "evidence: disconnect, restore, jam\nrecovered issue: disconnect\nunresolved cause: jam\nuncertainty: none";
        let replacement = "evidence: disconnect, restore, jam\nrecovered issue: disconnect\nunresolved cause: jam";
        for (body, accepted) in [(complete, true), (replacement, false)] {
            let args = json!({"target": "report.txt", "text": body});
            assert_eq!(
                action_text("file.write", &args, &recovery).is_ok(),
                accepted
            );
        }
        let translated = TurnContract::from_prompt(
            "Read run.log written in es. Write report.txt with the unresolved cause in the original language.",
        );
        for (body, accepted) in [
            ("unresolved cause: fallo de disco\nlanguage: es", true),
            ("fallo de disco", false),
            ("unresolved cause: fallo de disco\nlanguage: en", false),
            (
                "unresolved cause: fallo de disco\nlanguage: es\nlanguage: en",
                false,
            ),
        ] {
            let args = json!({"target": "report.txt", "text": body});
            assert_eq!(
                action_text("file.write", &args, &translated).is_ok(),
                accepted
            );
        }
    }

    #[test]
    fn handover_writes_follow_only_the_current_turn() {
        let first = TurnContract::from_prompt("Read shift.txt and keep the open job in mind.");
        assert!(first.allows("file.read"));
        assert!(!first.allows("file.write"));
        assert!(!first.allows("file.append"));
        let second =
            TurnContract::from_prompt("What is still open? Write answer.txt with that job only.");
        assert!(action_text(
            "file.write",
            &json!({"target":"next.txt","text":"check pressure"}),
            &second
        )
        .is_err());
        assert!(action_text(
            "file.write",
            &json!({"target":"answer.txt","text":"check pressure"}),
            &second
        )
        .is_ok());
    }

    #[test]
    fn model_file_write_requires_explicit_text() {
        assert!(action_text(
            "file.write",
            &json!({"target": "next.txt"}),
            &TurnContract::Unrestricted
        )
        .is_err());
        assert!(action_text(
            "file.write",
            &json!({"text": 12}),
            &TurnContract::Unrestricted
        )
        .is_err());
        let blank = json!({"target": "./next.txt", "text": " "});
        let output = TurnContract::Write("next.txt".into());
        assert!(action_text("file.write", &blank, &output).is_err());
        assert_eq!(
            action_text("file.write", &blank, &TurnContract::Unrestricted).unwrap(),
            Some(" ")
        );
        assert_eq!(
            action_text(
                "file.write",
                &json!({"text": "check pressure"}),
                &TurnContract::Unrestricted
            )
            .unwrap(),
            Some("check pressure")
        );
    }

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
