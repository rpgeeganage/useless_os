use crate::caller;
use crate::runtime::Runtime;
use serde_json::{json, Value};

pub(crate) const PROTOCOL: &str = "0.2.0";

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
                "capability": crate::capability::for_action(&name),
                "description": tool_help(&name),
            "args_schema": crate::harness::tool_schema(&name),
            "output": "string",
            "effect": effect_of(&name),
            "retry": retry_of(&name),
            "reason_codes": ["TOOL_NOT_FOUND", "PERMISSION_DENIED"]
        })
    })
    .collect::<Vec<_>>();
    let advertised_actions = tools
        .iter()
        .filter_map(|tool| tool.get("name").and_then(Value::as_str).map(str::to_string))
        .collect::<Vec<_>>();
    let capability_info = crate::capability::describe(runtime, &advertised_actions);
    json!({
        "protocol_version": PROTOCOL,
        "role": "body",
        "capability_contract": crate::capability::CONTRACT_VERSION,
        "target": capability_info["target"].clone(),
        "isolation": {
            "workspace": if caller::current_caller().is_some() { "named_caller" } else { "operator" },
            "per_agent_sandbox": false
        },
        "capabilities": capability_info["capabilities"].clone(),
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
        "capability_contract": advertised
            .get("capability_contract")
            .cloned()
            .unwrap_or(json!(crate::capability::CONTRACT_VERSION)),
        "target": advertised.get("target").cloned().unwrap_or(json!({})),
        "isolation": advertised.get("isolation").cloned().unwrap_or(Value::Null),
        "agent_capabilities": advertised.get("capabilities").cloned().unwrap_or(json!([])),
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
    if crate::factory::mutates(tool)
        && !durable_id.is_some_and(|s| !s.trim().is_empty())
        && (session_id.trim().is_empty() || tool_call_id.trim().is_empty())
    {
        return tool_error(
            seq + 1,
            session_id,
            tool_call_id,
            "INVALID_MESSAGE",
            "factory changes require session_id and tool_call_id or a durable_id",
        );
    }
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
    if crate::factory::mutates(name)
        || name.starts_with("file.write")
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
        "media.copy_in" => "Copy from a removable disk path in target into the workspace path in text.".into(),
        "media.copy_out" => "Copy a workspace path in target onto the removable disk path in text.".into(),
        "watch.set" => "Name a guest as the watcher in target. Empty target clears the watcher.".into(),
        "flipper.gpio" => "Read or set one Flipper GPIO pin named in target. Text is read, in, out, set 0, or set 1.".into(),
        "flipper.nfc.write" => "Present a Flipper .nfc path from target. Text is emulate or write.".into(),
        "flipper.ir" => "Receive or send infrared. Target is rx or tx. Text is send payload when target is tx.".into(),
        "flipper.subghz" => "Receive or send Sub-GHz. Target is rx or tx. Text is a frequency or saved Flipper file.".into(),
        "flipper.hid" => "Type the short string in text through Flipper USB HID.".into(),
        "flipper.console" => "Show, press, or read the Flipper console. Target is show, press, or read.".into(),
        "script.run" => "Direct local operator only. Target is a workspace script or inline. Text is the command.".into(),
        "code.write" => "Direct local operator only. Write program text into the workspace file named in target.".into(),
        "bind.register" => "Register a device alias in target. Optional text is the recipient.".into(),
        "bind.arrive" => "Check arrival for the alias in target against device events.".into(),
        "bind.ack" => "Acknowledge an arrival. Target is the alias. Text is JSON with arrival_id and cursor.".into(),
        "job.preview" => "Simulate a JSON array of planned file actions from text. This is not a live write.".into(),
        "job.decision" => "Retrieve the caller's recorded decision named in target.".into(),
        "fixture.save" => "Save a local correction fixture from JSON in text.".into(),
        "mind.audition" => "Compare current and candidate models from JSON in text. The result is simulated.".into(),
        "watch.bind" => "Register the watch id in target and record the observed interval.".into(),
        "watch.status" => "Read watch state, including observed interval and coverage gaps.".into(),
        "watch.revoke" => "Revoke the watch id in target.".into(),
        "job.submit" => "Store a resumable job. Target is the operation id. Text is the payload.".into(),
        "capacity.survive" => "Simulate resource loss from optional JSON in text.".into(),
        "job.classify" => "Classify available run evidence. Optional target is a run id. Inspect the simulation flag.".into(),
        "job.compat" => "Assess compatibility from optional JSON in text.".into(),
        "upgrade.rank" => "Rank upgrade candidates from optional JSON in text against recorded gaps.".into(),
        "support.ask" => "Inspect the local support decision for the peer id in target.".into(),
        "fact.choose" => "Choose a fact from JSON candidates and evidence flags in text.".into(),
        "statement.apply" => "Apply a statement. Target is the statement id. Text is JSON evidence.".into(),
        "guest.replace" => "Evaluate labeled runs for a guest replacement. Optional target rollback withholds the switch.".into(),
        "batch.ask" => "Ask a local peer fixture. Target is the peer id. Text is JSON with batch_ref, request_id, and expiry.".into(),
        "guest.summary" => "Inspect guest status and history for the guest id in target.".into(),
        "boot.recovery" => "Read the last boot recovery outcome.".into(),
        "self.read" => "Returns and writes the self-model".into(),
        "prompt.read" => "Returns vault prompt text if policy allows reading prompt".into(),
        "mind.ask" => "Requests a direct completion from the selected driver.".into(),
        "mind.enhance" => "Development operator can request external assistance with a configured key.".into(),
        "skill.list" => "Returns the skill catalog of name and description".into(),
        "skill.read" => "Returns one vault SKILL.md".into(),
        "file.append" => "Appends to a workspace file".into(),
        "file.delete" => "Deletes a workspace file".into(),
        "file.copy" => "Copies a workspace file".into(),
        "file.move" => "Moves a workspace file".into(),
        "file.find" => "Finds workspace names that contain the text".into(),
        "file.download" => "Downloads a file into the workspace if the host is allowed".into(),
        "dir.pwd" => "Prints the session directory, / at home".into(),
        "dir.list" => "Lists names in the session directory or the given path".into(),
        "dir.chdir" => "Changes the session directory inside the workspace".into(),
        "dir.make" => "Creates a workspace folder".into(),
        "dir.delete" => "Deletes an empty workspace folder".into(),
        "dir.copy" => "Copies a workspace folder and its contents".into(),
        "net.fetch" => "Fetches the URL with curl if the host is allowed. Browse and download also keep cookies in mind/cookies.txt".into(),
        "browse.open" => "Normalizes a site name such as google to https, fetches title, text, and links for the mind, renders the page on this device, and sets the viewer. It does not open the operator desktop browser".into(),
        "cam.list" => "Lists cameras".into(),
        "cam.snap" => "Saves a JPEG under workspace/camera/".into(),
        "media.show" => "Shows a workspace image in the viewer".into(),
        "screen.snap" => "Saves a screenshot under workspace/screen/".into(),
        "audio.list" => "Lists sound devices".into(),
        "audio.play" => "Plays a workspace sound".into(),
        "clip.read" => "Reads the clipboard".into(),
        "clip.write" => "Writes the clipboard".into(),
        "world.read" => "Reads one world fact or the whole world".into(),
        "world.write" => "Stores a durable world fact".into(),
        "world.find" => "Finds world facts by name or text".into(),
        "world.forget" => "Deletes one world fact".into(),
        "world.backup" => "Packs the workspace into backups/backup-<unix>.tar.gz".into(),
        "gap.record" => "Records a job the catalog cannot do".into(),
        "remind.set" => "Sets a reminder. Time is Unix, minutes, or 10s, 5m, 1h".into(),
        "remind.list" => "Lists reminders".into(),
        "remind.cancel" => "Cancels a reminder".into(),
        "patrol.read" => "Returns the latest sentinel patrol".into(),
        "media.list" => "Lists removable disks the body can see".into(),
        "watch.read" => "Returns the watch guest and recent watch notices".into(),
        "net.status" => "Returns hostname, default-route flag, and interface states".into(),
        "net.conn" => "Returns current network connections when the host exposes them".into(),
        "svc.list" => "Returns machine services when systemd is available".into(),
        "svc.status" => "Returns whether that service is active".into(),
        "user.list" => "Returns user names and ids".into(),
        "sys.log" => "Returns recent machine log lines".into(),
        "time.read" => "Returns Unix time and UTC".into(),
        "health.read" => "Returns hostname, OS, load, CPU count, memory, and uptime when the host exposes them".into(),
        "proc.list" => "Returns the body role, guest records, and machine processes".into(),
        "log.read" => "Returns recent audit lines".into(),
        "file.stat" => "Returns file or folder kind, size, and modified time".into(),
        "file.pack" => "Packs a workspace folder into a .tar.gz archive".into(),
        "file.unpack" => "Unpacks a workspace archive after rejecting links and escaping paths".into(),
        "pkg.search" => "Looks up a Debian package and returns version, sources, and download URIs".into(),
        "pkg.install" => "Package-manager privileges required. Review the package decision.".into(),
        "secret.ask" => "Direct hidden prompt. Defaults to frontier. Keep the value out of chat.".into(),
        "guest.spawn" => "Builds a guest agent and starts guest-serve".into(),
        "guest.build" => "Builds a guest agent and starts guest-serve".into(),
        "guest.tell" => "Asks a running guest to do work and returns its reply".into(),
        "guest.list" => "Returns guest records".into(),
        "guest.kill" => "Sends SIGTERM only if the stored pid is still that guest".into(),
        "factory.metrics" => "Read aggregate gauges over up to 32 recent jobs and 32 operations in this caller scope. Optional JSON text with minutes, history (gauge keys) and targets starts device sampling. No identifiers, prompts, inputs or outputs.".into(),
        "factory.negotiate" => "Check capabilities, storage, required files, isolation and program_sha256. Send objective JSON text to simulate the plan, dependencies and estimates without dispatch.".into(),
        "factory.objective" => "JSON with program, program_sha256, goal, optional files keyed by pipeline and deploy. Poll factory.progress. A discovered workflow sends JSON with workflow, ref, op and input.".into(),
        "factory.progress" => "Read the operation timeline. For verified application docs use text documentation. Use text recovery for an operation or incident for a program. For a notification add JSON text with wait_seconds up to 20. Omit target for releases, traffic, incidents, schedules and budget reservations. A discovered workflow sends JSON with workflow, ref and a read op or resume.".into(),
        "factory.memory" => "Read caller memory or add a short decision as plain text.".into(),
        "factory.schedule" => "Send status, start or stop for approved maintenance, dependency checks, worker calls and pruning. Inspect blocked and next_action. Authorized prune removes expired unused snapshots.".into(),
        "factory.rollout" => "Send program and op check, advance, rollback, invoke, service-start, service-status, request or service-stop. Service backups use service-backup, service-verify or service-restore with backup.slot and backup.sha256 for replacement or stopped restore. For invoke supply pipeline, input and optional expect. For request supply api with method, path, key and body. Poll factory.progress.".into(),
        "factory.onboard" => "Check a task without starting it. Target a task such as sandbox or repair. Optional JSON text selects program, pipeline, event and isolation. For sandbox choose language and session. For build use test_only. Eligible tasks accept ordered candidates instead of isolation and min_ram_mib or min_free_mib. For private-check send exactly verification, version and a discovered isolation, optionally headroom true. A discovered workflow target takes JSON ref. It does not submit.".into(),
        "factory.discover" => "List approved pipelines, installed task skills, signing public key, job capacity and delivery features. Use factory.onboard for a selected task. Repeat its isolation in top-level job JSON.".into(),
        "factory.execute" => "Run a device-owned pipeline on a pinned project with a goal or proposed edits. Collect the verified patch with factory.artifacts.".into(),
        "factory.resume" => "Recheck an interrupted pipeline candidate when factory.status reports resumable. Use the same job name.".into(),
        "factory.event" => "Diagnose a permitted incident and propose a checked patch. Never publishes changes.".into(),
        "factory.artifacts" => "Read a completed job’s signed evidence, patch, changed sources or file inventory.".into(),
        "factory.publish" => "Publish a verified job using an explicitly authorized Git or draft pull request adapter.".into(),
        "factory.solve" => "Generate Python from a goal, run caller tests and check the answer in a managed sandbox. Opt-in model use, at most one repair.".into(),
        "factory.prepare" => "Check a pinned repository and its tools in a disposable sandbox. Return blockers and a draft pipeline through factory.status.".into(),
        "factory.submit" => "Delegate approved project work to a fresh sandbox. For tests alone set test_only true with source and omit task and expect. A verification check sends only verification, version and the discovered isolation.".into(),
        "sandbox.run" => "Run enabled Python (python) or Node.js, Go or Rust (language and code) with optional tests, input and expect. Fresh by default. A permitted session uses ttl_seconds and max_runs, then id. No host execution.".into(),
        "factory.status" => "Read progress, output, verification and cleanup. Optionally send the original job JSON to confirm the request matches. For a private check send feedback or {\"receipt\":{version,base,head}} to verify the stored receipt with the operator-pinned key. Use a fresh call ID.".into(),
        "factory.jobs" => "List this caller’s recent factory jobs and analytics for verification, timing, runtime resource samples, recovery, cost, cleanup and telemetry delivery.".into(),
        "factory.cancel" => "Stop a job at the next stage boundary and request cleanup. For an objective and its children send text objective and the operation name. To close a retained workspace send text session and its job name.".into(),
        "sandbox.status" => "Check the selected OpenShell, Docker, gVisor or Kata runtime, or inspect one of your managed builds.".into(),
        "sandbox.create" => "Create a fresh managed sandbox for one repository worker. Use the same name for factory.build.".into(),
        "sandbox.remove" => "Delete your managed sandbox after removing its installed worker.".into(),
        "factory.build" => "Stage an approved repository revision in a fresh sandbox and build it there.".into(),
        "factory.test" => "Run the built project's test suite inside its sandbox. Only a passing project may be installed.".into(),
        "factory.plan" => "Ask how to install another agent. Omit args for instructions or supply a name and a SKILL.md or repository descriptor.".into(),
        "factory.install" => "Install a role or approved worker for this caller after factory.plan.".into(),
        "factory.list" => "List this caller’s installed roles and workers.".into(),
        "factory.run" => "Run an approved worker with task input or return the A2A message for an installed role.".into(),
        "factory.remove" => "Forget this caller’s installed role or worker.".into(),
        "agent.deploy" => "Starts an agent runtime from a manifest and a staged executable".into(),
        "agent.list" => "Lists deployed agent runtimes".into(),
        "agent.status" => "Returns deployment state for one agent runtime".into(),
        "agent.stop" => "Stops one deployed agent runtime".into(),
        "agent.restart" => "Restarts one deployed agent runtime from its saved manifest".into(),
        "agent.remove" => "Stops and removes one deployed agent runtime record".into(),
        "agent.logs" => "Reads captured stdout or stderr for one deployed agent runtime".into(),
        "flipper.list" => "Lists USB and Bluetooth Flipper devices".into(),
        "flipper.status" => "Returns Flipper device, power, and Bluetooth facts".into(),
        "flipper.storage" => "Lists Flipper storage".into(),
        "flipper.nfc.read" => "Scans an NFC tag with the Flipper.".into(),
        "usb.list" => "Lists USB and companion devices.".into(),
        "event.list" => "Lists recorded attach, detach, and network notices".into(),
        "capacity.read" => "Read current hardware tier, limited features, reasons and job concurrency".into(),
        "memory.read" => "Reads one SQLite memory or the whole memory list".into(),
        "memory.write" => "Stores agent memory in SQLite".into(),
        "memory.find" => "Finds memories by name or text".into(),
        "memory.forget" => "Deletes one memory".into(),
        "code.run" => "Direct local operator only. Applies platform-specific write restrictions.".into(),
        "calendar.add" => "Adds a calendar event".into(),
        "calendar.list" => "Lists calendar events".into(),
        "calendar.cancel" => "Cancels a calendar event".into(),
        "mail.send" => "Sends local device mail, or internet mail when the recipient contains @".into(),
        "mail.list" => "Lists local mail".into(),
        "mail.read" => "Reads one local message".into(),
        "mail.delete" => "Deletes one local message".into(),
        "speech.speak" => "Speaks a short message".into(),
        "speech.listen" => "Listens for a short phrase".into(),
        "crypt.enable" => "Seals the owner memory database.".into(),
        "crypt.status" => "Reports the owner memory lock configuration.".into(),
        "crypt.unlock" => "Unlocks the owner memory database.".into(),
        "auth.enable" => "Turns caller authentication on".into(),
        "auth.status" => "Reports caller authentication".into(),
        "caller.add" => "Issues or rotates a caller token after authentication is enabled.".into(),
        "caller.list" => "Lists caller names".into(),
        "caller.revoke" => "Revokes a caller token".into(),
        "peer.add" => "Adds a peer device".into(),
        "peer.list" => "Lists peer devices".into(),
        "peer.scan" => "Lists Useless OS devices advertised on the local network".into(),
        "peer.ping" => "Checks a peer device".into(),
        "peer.login" => "Logs into a peer as a named caller and stores that caller token".into(),
        "peer.tell" => "Requests a peer turn using the stored credential.".into(),
        "peer.status" => "Reads a peer hello".into(),
        "observe.read" => "Read observations for the run id in target. Optional text is page JSON.".into(),
        "observe.eval" => "Evaluate the run id in target against optional rule JSON in text.".into(),
        "run.compare" => "Compare the reference run in target with the candidate run in text.".into(),
        "question.ask" => "Ask a question. Target is the question id. Text is JSON with event_a, event_b, and expires_at.".into(),
        "question.read" => "Read the question after processing events.".into(),
        "question.cancel" => "Cancel the caller's question.".into(),
        "job.apply" => "Apply a preview. Target is the preview id. Optional text is matching content.".into(),
        "receipt.read" => "Look up the receipt for a runtime request.".into(),
        "job.replay" => "Replay the run id in target. Text may be gap or move_detach.".into(),
        "value.report" => "Report unique independently verified jobs. Optional text may include caller estimates.".into(),
        "statement.open" => "Open a statement. Target is the statement id. Text is JSON with batch, original, and status.".into(),
        "statement.poll" => "Poll a statement. Target is the statement id. Text is a numeric cursor.".into(),
        "handover.offer" => "Create an offer and return its handover ID.".into(),
        "handover.accept" => "Accept as the intended recipient.".into(),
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

pub(crate) fn tool_error(
    seq: u64,
    session_id: &str,
    tool_call_id: &str,
    code: &str,
    message: &str,
) -> Value {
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
