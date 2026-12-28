use crate::bundle::Bundle;
use crate::llm::{self, LlmDriver, LlmState};
use crate::policy::Policy;
use crate::selfmodel::SelfModel;
use crate::state::{GuestRecord, Home, StateError};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum GateError {
    #[error("{0}")]
    Denied(String),
    #[error(transparent)]
    State(#[from] StateError),
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Llm(#[from] llm::LlmError),
}

pub struct Request<'a> {
    pub action: &'a str,
    pub target: Option<&'a str>,
    pub text: Option<&'a str>,
}

/// The gate decision is independent of the handler's eventual outcome.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Decision {
    Unavailable,
    NotInPolicy,
    Capacity,
    Rights,
    ApprovalRequired,
    Denied,
    Admitted,
}

pub fn execute(
    home: &Home,
    bundle: &Bundle,
    request: Request<'_>,
    context: &crate::context::RequestContext,
) -> Result<String, GateError> {
    execute_with_decision(home, bundle, request, context, &mut None)
}

pub(crate) fn execute_with_decision(
    home: &Home,
    bundle: &Bundle,
    request: Request<'_>,
    context: &crate::context::RequestContext,
    decision: &mut Option<Decision>,
) -> Result<String, GateError> {
    if !home.is_booted() {
        return Err(GateError::State(StateError::NotBooted));
    }
    if crate::caller::deadline_expired() {
        return Err(GateError::Denied(
            "the turn deadline expired before a new effect".into(),
        ));
    }
    if model_execution_denied(context, request.action) {
        *decision = Some(Decision::Unavailable);
        audit_record(
            home,
            request.action,
            "deny",
            "not_available",
            context,
            &bundle.policy_hash,
            0,
        )?;
        return Err(GateError::Denied(format!(
            "{} is not available to a model request",
            request.action
        )));
    }
    let remote_mind = context.remote_mind();
    let handover_body = matches!(request.action, "handover.offer" | "handover.accept")
        && crate::caller::allows(&bundle.policy, request.action);
    if remote_mind && !crate::caller::mind_allows(&bundle.policy, request.action) && !handover_body
    {
        *decision = Some(Decision::Unavailable);
        audit_record(
            home,
            request.action,
            "deny",
            "not_available",
            context,
            &bundle.policy_hash,
            0,
        )?;
        return Err(GateError::Denied(format!(
            "{} is not available to a remote caller",
            request.action
        )));
    }
    if !bundle.policy.allows(request.action) {
        *decision = Some(Decision::NotInPolicy);
        audit_record(
            home,
            request.action,
            "deny",
            "not_in_policy",
            context,
            &bundle.policy_hash,
            0,
        )?;
        if crate::skills::find(&bundle.skills, request.action).is_some() {
            return Err(GateError::Denied(format!(
                "{} is a skill, not a body action. Request skill.read with that name.",
                request.action
            )));
        }
        return Err(GateError::Denied(format!(
            "action {} is not allowed",
            request.action
        )));
    }
    if let Err(reason) = crate::capacity::allows(home, request.action) {
        *decision = Some(Decision::Capacity);
        audit_record(
            home,
            request.action,
            "deny",
            "capacity",
            context,
            &bundle.policy_hash,
            0,
        )?;
        return Err(GateError::Denied(reason));
    }
    let actor = crate::rights::actor_for(
        home,
        context.remote_body()
            || crate::caller::current_origin() == Some(crate::context::Origin::A2c),
        remote_mind,
    );
    if !crate::rights::allows(home, &bundle.policy, actor, request.action) {
        *decision = Some(Decision::Rights);
        let denial = crate::rights::deny_reason(home, &bundle.policy, actor, request.action);
        audit_record(
            home,
            request.action,
            "deny",
            &denial.code,
            context,
            &bundle.policy_hash,
            0,
        )?;
        return Err(GateError::Denied(format!(
            "{} denied ({})",
            request.action, denial.code
        )));
    }

    let request_id = context.request_id.clone();
    let actor_id = crate::caller::current_caller().unwrap_or_else(|| match &context.actor {
        crate::context::Actor::Named(id) => id.clone(),
        crate::context::Actor::Guest(name) => name.clone(),
        _ => "owner".into(),
    });
    let started = std::time::Instant::now();
    if state_change(request.action) {
        audit_record(
            home,
            request.action,
            "start",
            "ok",
            context,
            &bundle.policy_hash,
            0,
        )?;
    }
    crate::receipt::start_with_task(
        home,
        &request_id,
        &actor_id,
        &crate::caller::current_channel(),
        request.action,
        bundle.policy.version,
        context.task_id.clone(),
    )
    .map_err(|err| GateError::Denied(format!("audit start failed: {err}")))?;

    if let Err(reason) = model_decision(home, context, request.action, request.target) {
        let code = if reason.contains("approval") {
            *decision = Some(Decision::ApprovalRequired);
            "approval_required"
        } else {
            *decision = Some(Decision::Denied);
            "denied"
        };
        audit_record(
            home,
            request.action,
            "deny",
            code,
            context,
            &bundle.policy_hash,
            started.elapsed().as_millis() as u64,
        )?;
        return Err(GateError::Denied(reason));
    }
    *decision = Some(Decision::Admitted);
    let result = match request.action {
        "self.read" => read_self(home, bundle, context),
        "prompt.read" => read_prompt(home, &bundle.policy),
        "llm.read" => read_llm(home, bundle),
        "llm.configure" => configure_llm(home, bundle, context, request.text),
        "llm.probe" => probe_llm(home, bundle, context),
        "mind.ask" => ask_mind(home, bundle, request.text),
        "mind.enhance" => enhance_mind(home, bundle, request.text),
        "file.read" => read_file(home, &bundle.policy, request.target),
        "file.write" => write_file(home, &bundle.policy, request.target, request.text),
        "file.append" => append_file(home, &bundle.policy, request.target, request.text),
        "file.delete" => delete_file(home, &bundle.policy, request.target),
        "file.copy" => copy_file(home, &bundle.policy, request.target, request.text),
        "file.move" => move_file(home, &bundle.policy, request.target, request.text),
        "file.download" => download_file(home, &bundle.policy, request.target, request.text),
        "file.find" => find_file(home, &bundle.policy, request.target),
        "dir.pwd" => pwd(home),
        "dir.list" => list_dir(home, &bundle.policy, request.target),
        "dir.chdir" => chdir(home, request.target),
        "dir.make" => make_dir(home, &bundle.policy, request.target),
        "dir.delete" => delete_dir(home, &bundle.policy, request.target),
        "dir.copy" => copy_dir(home, &bundle.policy, request.target, request.text),
        "skill.list" => list_skills(bundle, &bundle.policy),
        "skill.read" => read_skill(home, bundle, &bundle.policy, request.target, request.text),
        "secret.ask" => ask_secret(home, request.target),
        "secret.store" => crate::secret::store_remote(home, request.target, request.text)
            .map_err(GateError::Denied),
        "secret.status" => secret_status(home),
        "net.fetch" => fetch_url(&bundle.policy, request.target),
        "net.status" => read_net_status(),
        "net.conn" => read_connections(),
        "time.read" => read_time(),
        "health.read" => read_health(),
        "disk.read" => read_disk(home, &bundle.policy, request.target),
        "proc.list" => list_proc(home),
        "svc.list" => list_services(),
        "svc.status" => service_status(request.target),
        "user.list" => list_users(home),
        "sys.log" => read_machine_log(home, request.target),
        "log.read" => read_log(home, request.target),
        "watch.rehearse" => {
            crate::rehearse::rehearse_json(request.target.unwrap_or(""), request.text)
                .map_err(GateError::Denied)
        }
        "file.stat" => stat_file(home, &bundle.policy, request.target),
        "file.pack" => pack_file(home, &bundle.policy, request.target, request.text),
        "file.unpack" => unpack_file(home, &bundle.policy, request.target, request.text),
        "pkg.search" => search_package(home, &bundle.policy, request.target),
        "pkg.install" => install_package(home, &bundle.policy, request.target),
        "guest.spawn" => build_guest(home, &bundle.policy, request.target, request.text),
        "guest.build" => build_guest(home, &bundle.policy, request.target, request.text),
        "guest.tell" => tell_guest(home, request.target, request.text, context),
        "guest.list" => list_guests(home),
        "guest.kill" => kill_guest(home, request.target),
        action
            if crate::factory::OPERATOR_ACTIONS.contains(&action)
                || crate::factory::ACTIONS.contains(&action)
                || crate::factory::SANDBOX_ACTIONS.contains(&action) =>
        {
            // Native model tools can execute on another thread. The request
            // actor still identifies the enrollment when thread locals do not.
            let actor = match &context.actor {
                crate::context::Actor::Named(id) => Some(id.clone()),
                _ => crate::caller::current_caller(),
            };
            crate::caller::with_caller(actor, || {
                crate::factory::execute(home, bundle, action, request.target, request.text)
            })
            .map_err(GateError::Denied)
        }
        "agent.deploy" | "agent.list" | "agent.status" | "agent.stop" | "agent.restart"
        | "agent.remove" | "agent.logs" => {
            crate::deploy::execute(home, request.action, request.target, request.text)
                .map_err(GateError::Denied)
        }
        "flipper.list" => flipper_call(home, || crate::flipper::list(home)),
        "flipper.status" => flipper_call(home, || crate::flipper::status(home)),
        "flipper.storage" => flipper_call(home, || crate::flipper::storage(home, request.target)),
        "flipper.gpio" => flipper_call(home, || {
            crate::flipper::gpio(home, request.target, request.text)
        }),
        "flipper.nfc.read" => flipper_call(home, || crate::flipper::nfc_read(home)),
        "flipper.nfc.write" => flipper_call(home, || {
            crate::flipper::nfc_write(home, request.target, request.text)
        }),
        "flipper.ir" => flipper_call(home, || {
            crate::flipper::ir(home, request.target, request.text)
        }),
        "flipper.subghz" => flipper_call(home, || {
            crate::flipper::subghz(home, request.target, request.text)
        }),
        "flipper.hid" => flipper_call(home, || crate::flipper::hid(home, request.text)),
        "flipper.console" => flipper_call(home, || {
            crate::flipper::console(home, request.target, request.text)
        }),
        "usb.list" => device_call(home, || {
            crate::events::list_usb(home).map_err(|err| err.to_string())
        }),
        "event.list" => device_call(home, || {
            crate::events::list_events(home).map_err(|err| err.to_string())
        }),
        "browse.open" => crate::desktop::browse_open(home, &bundle.policy, request.target)
            .map_err(GateError::Denied),
        "cam.list" => device_call(home, || crate::desktop::cam_list(home)),
        "cam.snap" => device_call(home, || crate::desktop::cam_snap(home, request.target)),
        "media.show" => crate::desktop::media_show(home, request.target).map_err(GateError::Denied),
        "screen.snap" => device_call(home, || crate::desktop::screen_snap(home)),
        "audio.list" => device_call(home, crate::desktop::audio_list),
        "audio.play" => device_call(home, || crate::desktop::audio_play(home, request.target)),
        "clip.read" => device_call(home, || crate::desktop::clip_read(home)),
        "clip.write" => device_call(home, || crate::desktop::clip_write(home, request.text)),
        "world.read" => crate::world::read(home, request.target).map_err(GateError::Denied),
        "world.write" => {
            crate::world::write(home, request.target, request.text).map_err(GateError::Denied)
        }
        "world.find" => crate::world::find(home, request.target).map_err(GateError::Denied),
        "world.forget" => crate::world::forget(home, request.target).map_err(GateError::Denied),
        "world.backup" => owner_world(home, || crate::world::backup(home)),
        "gap.record" => owner_world(home, || {
            crate::world::record_gap(home, request.target, request.text)
        }),
        "remind.set" => {
            crate::remind::set(home, request.target, request.text).map_err(GateError::Denied)
        }
        "remind.list" => crate::remind::list(home).map_err(GateError::Denied),
        "remind.cancel" => crate::remind::cancel(home, request.target).map_err(GateError::Denied),
        "patrol.read" => owner_world(home, || crate::patrol::read(home)),
        "media.list" => owner_world(home, || crate::media::list(home)),
        "media.copy_in" => owner_world(home, || {
            let devices = crate::events::scan(home);
            let _ = crate::journal::sync_stub_sources(home, &devices);
            let copied = crate::media::copy_in(home, request.target, request.text)?;
            if let (Some(target), Some(dest_name)) = (request.target, request.text) {
                if let (Ok(source), Ok(dest)) = (
                    crate::media::source_file(home, target),
                    crate::media::dest_file(home, dest_name),
                ) {
                    let _ = crate::journal::verify_open_stub_copy(home, &source, &dest);
                }
            }
            Ok(copied)
        }),
        "media.copy_out" => owner_world(home, || {
            crate::media::copy_out(home, request.target, request.text)
        }),
        "watch.set" => owner_world(home, || crate::world::set_watch(home, request.target)),
        "watch.read" => owner_world(home, || crate::world::read_watch(home)),
        "capacity.read" => crate::capacity::read(home).map_err(GateError::Denied),
        "memory.read" => crate::store::read_memory(home, request.target).map_err(GateError::Denied),
        "memory.write" => crate::store::write_memory(
            home,
            request.target.unwrap_or(""),
            request.text.unwrap_or(""),
            "note",
        )
        .map_err(GateError::Denied),
        "memory.find" => crate::store::find_memory(home, request.target).map_err(GateError::Denied),
        "memory.forget" => {
            crate::store::forget_memory(home, request.target).map_err(GateError::Denied)
        }
        "script.run" => {
            crate::script::run(home, request.target, request.text).map_err(GateError::Denied)
        }
        "code.write" => {
            crate::code::write(home, request.target, request.text).map_err(GateError::Denied)
        }
        "code.run" => {
            crate::code::run(home, request.target, request.text).map_err(GateError::Denied)
        }
        "calendar.add" => {
            crate::calendar::add(home, request.target, request.text).map_err(GateError::Denied)
        }
        "calendar.list" => crate::calendar::list(home).map_err(GateError::Denied),
        "calendar.cancel" => {
            crate::calendar::cancel(home, request.target).map_err(GateError::Denied)
        }
        "mail.setup" => owner_world(home, || {
            crate::mail::setup(home, request.target, request.text)
        }),
        "mail.status" => owner_world(home, || crate::mail::status(home)),
        "mail.send" => {
            crate::mail::send(home, request.target, request.text).map_err(GateError::Denied)
        }
        "mail.list" => crate::mail::list(home).map_err(GateError::Denied),
        "mail.read" => crate::mail::read(home, request.target).map_err(GateError::Denied),
        "mail.delete" => crate::mail::delete(home, request.target).map_err(GateError::Denied),
        "wifi.list" => owner_world(home, || crate::wifi::list(home)),
        "wifi.join" => owner_world(home, || crate::wifi::join(home, request.target)),
        "wifi.status" => owner_world(home, || crate::wifi::status(home)),
        "speech.speak" => owner_world(home, || crate::speech::speak(home, request.text)),
        "speech.listen" => owner_world(home, || crate::speech::listen(home)),
        "crypt.enable" => owner_world(home, || crate::crypt::enable(home)),
        "crypt.status" => owner_world(home, || crate::crypt::status(home)),
        "crypt.unlock" => owner_world(home, || crate::crypt::unlock(home)),
        "auth.enable" => owner_world(home, || crate::auth::enable(home)),
        "auth.status" => owner_world(home, || crate::auth::status(home)),
        "caller.add" => owner_world(home, || {
            crate::auth::issue_caller(home, request.target.unwrap_or(""))
        }),
        "caller.list" => owner_world(home, || crate::auth::list_callers(home)),
        "caller.revoke" => owner_world(home, || {
            crate::auth::revoke_caller(home, request.target.unwrap_or(""))
        }),
        "peer.add" => owner_world(home, || {
            crate::peer::add(home, request.target, request.text)
        }),
        "peer.list" => owner_world(home, || crate::peer::list(home)),
        "peer.scan" => owner_world(home, || crate::discover::scan(home)),
        "peer.ping" => owner_world(home, || crate::peer::ping(home, request.target)),
        "peer.login" => owner_world(home, || {
            crate::peer::login(home, request.target, request.text)
        }),
        "peer.tell" => owner_world(home, || {
            crate::peer::tell(home, request.target, request.text)
        }),
        "peer.status" => owner_world(home, || crate::peer::status(home, request.target)),
        action if crate::agentjob::handles(action) => {
            crate::agentjob::dispatch(home, action, request.target, request.text)
                .map_err(GateError::Denied)
        }
        other => Err(GateError::Denied(format!("unknown action {other}"))),
    };

    let elapsed = started.elapsed().as_millis() as u64;
    match &result {
        Ok(_) => audit_record(
            home,
            request.action,
            "allow",
            "ok",
            context,
            &bundle.policy_hash,
            elapsed,
        )?,
        Err(GateError::Denied(_)) => audit_record(
            home,
            request.action,
            "deny",
            "denied",
            context,
            &bundle.policy_hash,
            elapsed,
        )?,
        Err(_) => audit_record(
            home,
            request.action,
            "error",
            "handler_error",
            context,
            &bundle.policy_hash,
            elapsed,
        )?,
    }
    let status = match &result {
        Ok(_) if request.action == "file.read" => "verified",
        Ok(_) => "applied",
        Err(GateError::Denied(_)) => "denied",
        Err(_) => "unknown",
    };
    let reason = match &result {
        Ok(_) => "",
        Err(GateError::Denied(reason)) => reason.as_str(),
        Err(_) => "runtime error",
    };
    if crate::receipt::finish(crate::receipt::Finish {
        home,
        request_id: &request_id,
        actor_id: &actor_id,
        origin: &crate::caller::current_channel(),
        action: request.action,
        policy_version: bundle.policy.version,
        status,
        reason,
        output_ref: request
            .target
            .filter(|_| result.is_ok())
            .map(|value| value.to_string()),
        duration_ms: started.elapsed().as_millis() as u64,
        task_id: context.task_id.clone(),
    })
    .is_err()
        && result.is_ok()
    {
        return Err(GateError::Denied(
            "effect unknown after receipt write failure".into(),
        ));
    }
    result
}

fn read_self(
    home: &Home,
    bundle: &Bundle,
    context: &crate::context::RequestContext,
) -> Result<String, GateError> {
    if context.remote_mind() || context.remote_body() {
        let actor = crate::rights::actor_for(home, context.remote_body(), context.remote_mind());
        let rights = crate::rights::effective(home, &bundle.policy, actor).allowed_actions;
        return Ok(serde_json::json!({
            "rights": rights,
            "model": bundle.llm.model.name,
            "capacity": crate::capacity::notice(home),
        })
        .to_string());
    }
    let guests = refresh_guests(home)?;
    let model = SelfModel {
        device: "Useless OS".into(),
        booted: true,
        prompt_hash: bundle.prompt_hash.clone(),
        policy_hash: bundle.policy_hash.clone(),
        bundle_hash: bundle.bundle_hash.clone(),
        llm_driver: bundle.llm.driver.clone(),
        llm_model: bundle.llm.model.name.clone(),
        llm_model_hash: bundle.model_hash.clone(),
        skills_hash: bundle.skills_hash.clone(),
        frontier_ready: llm::frontier_ready(home),
        rights: bundle.policy.actions.clone(),
        guests,
        health: if home.guest.is_some() {
            "ok".into()
        } else {
            crate::patrol::snapshot(home)
                .map(|patrol| patrol.health)
                .unwrap_or_else(|_| "ok".into())
        },
        owner_alive: home.owner_pid_path().exists(),
        model_resident: home.llama_url_path().exists(),
        history_turns: crate::mind::load_history(home)
            .map(|lines| lines.len() / 2)
            .unwrap_or(0),
        disk_free_bytes: crate::observe::disk_status(
            &home.workspace_dir(),
            &home.workspace_dir(),
            ".",
        )
        .map(|disk| disk.filesystem_free_bytes)
        .unwrap_or(0),
        devices: if home.guest.is_some() {
            Vec::new()
        } else {
            crate::events::attached_names(home)
        },
        world_facts: crate::world::load_facts(home)
            .map(|facts| facts.len())
            .unwrap_or(0),
        reminders_open: crate::remind::open_count(home),
        watch_guest: if home.guest.is_some() {
            String::new()
        } else {
            crate::world::load_watch(home)
                .map(|watch| watch.guest)
                .unwrap_or_default()
        },
        capacity_tier: format!("{:?}", crate::capacity::current(home).tier).to_ascii_lowercase(),
        capacity_notice: crate::capacity::notice(home),
        memory_count: crate::store::count_memories(home),
    };
    fs::write(home.self_path(), serde_json::to_vec_pretty(&model)?)?;
    Ok(serde_json::to_string_pretty(&model)?)
}

fn read_prompt(home: &Home, policy: &Policy) -> Result<String, GateError> {
    if !policy.can_read("prompt") {
        return Err(GateError::Denied("prompt read is not allowed".into()));
    }
    if crate::caller::current_caller().is_some()
        || matches!(
            crate::caller::current_origin(),
            Some(
                crate::context::Origin::A2A
                    | crate::context::Origin::Acp
                    | crate::context::Origin::A2c
            )
        )
    {
        return Ok("prompt metadata is withheld from remote callers".into());
    }
    Ok(fs::read_to_string(home.vault_dir().join("prompt.md"))?)
}

fn read_llm(home: &Home, bundle: &Bundle) -> Result<String, GateError> {
    let state = LlmState {
        driver: bundle.llm.driver.clone(),
        model: bundle.llm.model.name.clone(),
        model_hash: bundle.model_hash.clone(),
        manifest_hash: bundle.llm_hash.clone(),
    };
    fs::write(home.llm_state_path(), serde_json::to_vec_pretty(&state)?)?;
    let mut value = serde_json::to_value(&state)?;
    if let Some(object) = value.as_object_mut() {
        let status = crate::provider::status(home, bundle);
        object.insert("provider".into(), status);
    }
    Ok(serde_json::to_string_pretty(&value)?)
}

fn configure_llm(
    home: &Home,
    bundle: &Bundle,
    context: &crate::context::RequestContext,
    text: Option<&str>,
) -> Result<String, GateError> {
    deny_remote_provider_admin(context)?;
    let saved = crate::provider::configure(home, bundle, text).map_err(GateError::Denied)?;
    crate::model::refresh_from_provider(home);
    Ok(saved)
}

fn probe_llm(
    home: &Home,
    bundle: &Bundle,
    context: &crate::context::RequestContext,
) -> Result<String, GateError> {
    deny_remote_provider_admin(context)?;
    match crate::provider::probe(home, bundle) {
        Ok(result) => {
            crate::model::refresh_from_provider(home);
            Ok(result)
        }
        Err(err) => {
            crate::model::write_status(home, crate::model::Status::Degraded, &err);
            Err(GateError::Denied(err))
        }
    }
}

fn deny_remote_provider_admin(context: &crate::context::RequestContext) -> Result<(), GateError> {
    if matches!(context.actor, crate::context::Actor::Named(_)) {
        return Err(GateError::Denied(
            "named callers cannot configure the provider".into(),
        ));
    }
    Ok(())
}

fn enhance_mind(home: &Home, bundle: &Bundle, text: Option<&str>) -> Result<String, GateError> {
    if home.guest.is_some() {
        return Err(GateError::Denied(
            "a guest cannot call the frontier enhancement".into(),
        ));
    }
    let task = text.unwrap_or("").trim();
    if task.is_empty() {
        return Err(GateError::Denied("mind.enhance text is required".into()));
    }
    if !bundle.policy.allows_driver("openai") {
        return Err(GateError::Denied(
            "frontier enhancement is not allowed by policy".into(),
        ));
    }
    if !llm::frontier_ready(home) {
        return Err(GateError::Denied(
            "frontier driver key is not configured".into(),
        ));
    }
    let driver = llm::OpenAiDriver;
    let _lock = ModelLock::acquire(home)?;
    let system = format!(
        "You enhance the local mind of Useless OS. Answer the task. Do not ask for secrets.\n\
These Agent Skills are available. Use a skill when its description matches the task.\n\
The local mind may include a full SKILL.md in the task when instructions are needed.\n\
{}",
        crate::skills::catalog(&bundle.skills)
    );
    Ok(driver.complete(&home.vault_dir(), &system, task, &bundle.llm.runtime)?)
}

fn ask_mind(home: &Home, bundle: &Bundle, text: Option<&str>) -> Result<String, GateError> {
    let user = text.unwrap_or("").trim();
    if user.is_empty() {
        return Err(GateError::Denied("mind.ask text is required".into()));
    }
    if !bundle.policy.allows_driver(&bundle.llm.driver) {
        return Err(GateError::Denied(format!(
            "llm driver {} is not allowed by policy",
            bundle.llm.driver
        )));
    }
    complete_with_driver(home, bundle, &bundle.prompt, user)
}

fn append_file(
    home: &Home,
    policy: &Policy,
    target: Option<&str>,
    text: Option<&str>,
) -> Result<String, GateError> {
    if !policy.can_write("workspace") {
        return Err(GateError::Denied("workspace write is not allowed".into()));
    }
    let path = workspace_path(home, target)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let relative = workspace_relative(home, target)?;
    let mut file = crate::paths::open_append(&home.workspace_dir(), Path::new(&relative))
        .map_err(GateError::Denied)?;
    file.write_all(text.unwrap_or("").as_bytes())?;
    Ok(format!("updated {}", target.unwrap_or("")))
}

fn delete_file(home: &Home, policy: &Policy, target: Option<&str>) -> Result<String, GateError> {
    if !policy.can_write("workspace") {
        return Err(GateError::Denied("workspace write is not allowed".into()));
    }
    let path = workspace_path(home, target)?;
    if !path.is_file() {
        return Err(GateError::Denied("path is not a file".into()));
    }
    fs::remove_file(path)?;
    Ok(format!("deleted {}", target.unwrap_or("")))
}

fn copy_file(
    home: &Home,
    policy: &Policy,
    target: Option<&str>,
    text: Option<&str>,
) -> Result<String, GateError> {
    if !policy.can_read("workspace") || !policy.can_write("workspace") {
        return Err(GateError::Denied("workspace copy is not allowed".into()));
    }
    let from = workspace_path(home, target)?;
    let dest_name = text.ok_or_else(|| GateError::Denied("destination is required".into()))?;
    let to = workspace_path(home, Some(dest_name))?;
    if !from.is_file() {
        return Err(GateError::Denied("path is not a file".into()));
    }
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(&from, &to)?;
    Ok(format!("copied {} to {dest_name}", target.unwrap_or("")))
}

fn move_file(
    home: &Home,
    policy: &Policy,
    target: Option<&str>,
    text: Option<&str>,
) -> Result<String, GateError> {
    copy_file(home, policy, target, text)?;
    delete_file(home, policy, target)?;
    Ok(format!(
        "moved {} to {}",
        target.unwrap_or(""),
        text.unwrap_or("")
    ))
}

fn find_file(home: &Home, policy: &Policy, target: Option<&str>) -> Result<String, GateError> {
    if !policy.can_read("workspace") {
        return Err(GateError::Denied("workspace read is not allowed".into()));
    }
    let needle = target.unwrap_or("").trim().to_lowercase();
    if needle.is_empty() {
        return Err(GateError::Denied("search text is required".into()));
    }
    let mut hits = Vec::new();
    find_in_dir(&home.workspace_dir(), "", &needle, &mut hits)?;
    hits.sort();
    if hits.is_empty() {
        Ok("(none)".into())
    } else {
        Ok(hits.join("\n"))
    }
}

fn find_in_dir(
    dir: &Path,
    prefix: &str,
    needle: &str,
    hits: &mut Vec<String>,
) -> Result<(), GateError> {
    crate::paths::confined_join(dir, Path::new("."))
        .map_err(|_| GateError::Denied("path escapes the workspace".into()))?;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        crate::paths::confined_join(dir, Path::new(&name))
            .map_err(|_| GateError::Denied("path escapes the workspace".into()))?;
        let relative = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        if name.to_lowercase().contains(needle) {
            hits.push(relative.clone());
        }
        if path.is_dir() {
            find_in_dir(&path, &relative, needle, hits)?;
        }
    }
    Ok(())
}

fn make_dir(home: &Home, policy: &Policy, target: Option<&str>) -> Result<String, GateError> {
    if !policy.can_write("workspace") {
        return Err(GateError::Denied("workspace write is not allowed".into()));
    }
    let path = workspace_dir_path(home, target)?;
    fs::create_dir_all(&path)?;
    Ok(format!("made {}", target.unwrap_or(".")))
}

fn copy_dir(
    home: &Home,
    policy: &Policy,
    target: Option<&str>,
    text: Option<&str>,
) -> Result<String, GateError> {
    if !policy.can_read("workspace") || !policy.can_write("workspace") {
        return Err(GateError::Denied("workspace copy is not allowed".into()));
    }
    let from = workspace_dir_path(home, target)?;
    if !from.is_dir() {
        return Err(GateError::Denied("path is not a directory".into()));
    }
    let dest_name = text.ok_or_else(|| GateError::Denied("destination is required".into()))?;
    let to = workspace_join(home, dest_name)?;
    if to.exists() {
        return Err(GateError::Denied("destination already exists".into()));
    }
    if to.starts_with(&from) {
        return Err(GateError::Denied(
            "destination cannot be inside the source folder".into(),
        ));
    }
    copy_tree(&from, &to)?;
    Ok(format!("copied {} to {dest_name}", target.unwrap_or(".")))
}

fn copy_tree(from: &Path, to: &Path) -> Result<(), GateError> {
    if from.is_file() {
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(from, to)?;
        return Ok(());
    }
    if !from.is_dir() {
        return Err(GateError::Denied("path is not a file or folder".into()));
    }
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        crate::paths::confined_join(from, Path::new(&name))
            .map_err(|_| GateError::Denied("path escapes the workspace".into()))?;
        copy_tree(&entry.path(), &to.join(&name))?;
    }
    Ok(())
}

fn download_file(
    home: &Home,
    policy: &Policy,
    target: Option<&str>,
    text: Option<&str>,
) -> Result<String, GateError> {
    if !policy.can_write("workspace") {
        return Err(GateError::Denied("workspace write is not allowed".into()));
    }
    let raw = target.ok_or_else(|| GateError::Denied("url is required".into()))?;
    let url = parse_fetch_url(raw)?;
    if !policy.allows_host(&url.host) {
        return Err(GateError::Denied(format!(
            "host {} is not allowed",
            url.host
        )));
    }
    let dest_name = text
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.to_string())
        .unwrap_or_else(|| download_name(&url.href));
    let dest = workspace_join(home, &dest_name)?;
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let jar = crate::desktop::cookie_jar(home);
    let _ = fs::create_dir_all(home.mind_dir());
    let mut command = Command::new("curl");
    command
        .arg("-fsSL")
        .arg("--max-time")
        .arg("60")
        .arg("--max-filesize")
        .arg("33554432")
        .arg("-o")
        .arg(&dest);
    if jar.exists() || jar.parent().is_some_and(|parent| parent.exists()) {
        command.arg("-c").arg(&jar).arg("-b").arg(&jar);
    }
    let output = command
        .arg(&url.href)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()?;
    if !output.status.success() {
        let _ = fs::remove_file(&dest);
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(GateError::Denied(format!(
            "download failed: {}",
            err.trim()
        )));
    }
    if jar.exists() {
        let _ = crate::state::write_private(&jar, &fs::read_to_string(&jar).unwrap_or_default());
    }
    Ok(format!("saved {dest_name}"))
}

fn download_name(href: &str) -> String {
    let path = href
        .split('?')
        .next()
        .unwrap_or(href)
        .rsplit('/')
        .next()
        .unwrap_or("")
        .trim();
    if path.is_empty() || path.contains("..") || path.contains('/') {
        "download.bin".into()
    } else {
        path.to_string()
    }
}

fn delete_dir(home: &Home, policy: &Policy, target: Option<&str>) -> Result<String, GateError> {
    if !policy.can_write("workspace") {
        return Err(GateError::Denied("workspace write is not allowed".into()));
    }
    let path = workspace_dir_path(home, target)?;
    if path == home.workspace_dir() {
        return Err(GateError::Denied("home cannot be deleted".into()));
    }
    if !path.is_dir() {
        return Err(GateError::Denied("path is not a directory".into()));
    }
    fs::remove_dir(&path).map_err(|_| GateError::Denied("folder is not empty".into()))?;
    Ok(format!("deleted {}", target.unwrap_or("")))
}

fn list_skills(bundle: &Bundle, policy: &Policy) -> Result<String, GateError> {
    if !policy.can_read("skills") {
        return Err(GateError::Denied("skill read is not allowed".into()));
    }
    Ok(crate::skills::catalog(&bundle.skills))
}

fn read_skill(
    home: &Home,
    bundle: &Bundle,
    policy: &Policy,
    target: Option<&str>,
    text: Option<&str>,
) -> Result<String, GateError> {
    if !policy.can_read("skills") {
        return Err(GateError::Denied("skill read is not allowed".into()));
    }
    let name = target.ok_or_else(|| GateError::Denied("skill name is required".into()))?;
    let skill = crate::skills::find(&bundle.skills, name)
        .ok_or_else(|| GateError::Denied(format!("skill {name} was not found")))?;
    let companion = home
        .vault_dir()
        .join("skills")
        .join(name)
        .join("check.json");
    if companion.is_file() {
        let check = crate::skillcheck::load(&companion).map_err(GateError::Denied)?;
        let bound = crate::skillcheck::bind(home, name, &check, text).map_err(GateError::Denied)?;
        return Ok(format!(
            "{}\ncheck:{} max_tools:{}\nskill_ref:{} loaded:{}",
            skill.body, check.check, check.max_tools, bound.skill_ref, bound.loaded
        ));
    }
    Ok(skill.body.clone())
}

fn ask_secret(home: &Home, target: Option<&str>) -> Result<String, GateError> {
    if home.guest.is_some() {
        return Err(GateError::Denied("a guest cannot store a secret".into()));
    }
    let name = target.unwrap_or("frontier");
    if !matches!(name, "frontier" | "wifi" | "vault" | "auth" | "smtp") {
        return Err(GateError::Denied("unknown secret".into()));
    }
    let key = read_secret_value(home, name)?;
    if key.trim().is_empty() {
        return Err(GateError::Denied("secret is required".into()));
    }
    fs::create_dir_all(home.secrets_dir())?;
    match name {
        "frontier" => {
            crate::state::write_private(&home.frontier_key_path(), key.trim())?;
            crate::model::refresh_from_provider(home);
            Ok("frontier key stored".into())
        }
        "wifi" => {
            crate::state::write_private(&home.secrets_dir().join("wifi.key"), key.trim())?;
            Ok("wifi passphrase stored".into())
        }
        "vault" => {
            crate::state::write_private(&home.secrets_dir().join("vault.key"), key.trim())?;
            Ok("vault passphrase stored".into())
        }
        "auth" => {
            crate::state::write_private(&home.secrets_dir().join("auth.pass"), key.trim())?;
            Ok("caller passphrase stored".into())
        }
        "smtp" => {
            crate::state::write_private(&home.secrets_dir().join("smtp.pass"), key.trim())?;
            Ok("smtp password stored".into())
        }
        _ => Err(GateError::Denied("unknown secret".into())),
    }
}

fn secret_status(home: &Home) -> Result<String, GateError> {
    crate::secret::status(home).map_err(GateError::Denied)
}

fn read_secret_value(home: &Home, target: &str) -> Result<String, GateError> {
    use std::io::{self, BufRead, IsTerminal};
    if crate::secret::surface_mode() {
        return crate::secret::wait(home, target).map_err(GateError::Denied);
    }
    let stdin = io::stdin();
    if stdin.is_terminal() {
        return crate::secret::capture_line(true).map_err(GateError::Denied);
    }
    if target == "frontier" {
        if let Ok(value) = std::env::var("USELESS_FRONTIER_KEY") {
            if !value.trim().is_empty() {
                return Ok(value);
            }
        }
    }
    let mut line = String::new();
    stdin.lock().read_line(&mut line)?;
    Ok(line)
}

pub fn complete_with_driver(
    home: &Home,
    bundle: &Bundle,
    system: &str,
    user: &str,
) -> Result<String, GateError> {
    complete_formatted(home, bundle, system, user, false)
}

pub(crate) fn complete_formatted(
    home: &Home,
    bundle: &Bundle,
    system: &str,
    user: &str,
    json: bool,
) -> Result<String, GateError> {
    if !bundle.policy.allows_driver(&bundle.llm.driver) {
        return Err(GateError::Denied(format!(
            "llm driver {} is not allowed by policy",
            bundle.llm.driver
        )));
    }
    if crate::provider::active_mode(home, bundle) == "remote" {
        crate::provider::remote_ready(home, bundle).map_err(GateError::Denied)?;
        let _lock = ModelLock::acquire(home)?;
        return Ok(llm::openai_formatted(
            home,
            system,
            user,
            crate::provider::timeout_s(home),
            &crate::provider::endpoint(home, bundle),
            &crate::provider::model_name(home, bundle),
            json,
        )?);
    }
    if llm::core_driver(&bundle.llm.driver) {
        return Err(GateError::Denied("inference_unavailable".into()));
    }
    let model_path = if llm::remote_driver(&bundle.llm.driver) {
        home.vault_dir()
    } else {
        llm::verify_model(&home.vault_dir(), &bundle.llm)?
    };
    let driver = llm::driver_by_name(&bundle.llm.driver)?;
    let _lock = ModelLock::acquire(home)?;
    Ok(driver.complete(&model_path, system, user, &bundle.llm.runtime)?)
}

#[derive(Debug)]
pub(crate) struct ModelLock {
    path: PathBuf,
}

#[derive(Clone)]
pub(crate) struct ModelWait {
    pub deadline_ms: u64,
    pub pin: String,
    pub budget: std::sync::Arc<std::sync::atomic::AtomicU32>,
    pub cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub home: Home,
}

thread_local! {
    static MODEL_WAIT: std::cell::RefCell<Option<ModelWait>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
thread_local! {
    static TEST_CLOCK_MS: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

pub(crate) fn with_model_wait<T>(wait: ModelWait, work: impl FnOnce() -> T) -> T {
    MODEL_WAIT.with(|slot| {
        let previous = slot.replace(Some(wait));
        let result = work();
        slot.replace(previous);
        result
    })
}

#[cfg(test)]
pub(crate) fn set_test_clock(ms: Option<u64>) {
    TEST_CLOCK_MS.with(|slot| slot.set(ms));
}

#[cfg(test)]
pub(crate) fn hold_model(home: &Home) -> Result<ModelLock, GateError> {
    ModelLock::acquire(home)
}

fn clock_ms() -> u64 {
    #[cfg(test)]
    if let Some(fixed) = TEST_CLOCK_MS.with(|slot| slot.get()) {
        return fixed;
    }
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_millis() as u64)
        .unwrap_or(0)
}

fn recheck_wait(wait: &ModelWait) -> Result<(), GateError> {
    if wait.cancelled.load(std::sync::atomic::Ordering::SeqCst) || crate::caller::deadline_expired()
    {
        return Err(GateError::Denied("model wait cancelled".into()));
    }
    if clock_ms() > wait.deadline_ms {
        return Err(GateError::Denied("model wait expired".into()));
    }
    if wait.budget.load(std::sync::atomic::Ordering::SeqCst) == 0 {
        return Err(GateError::Denied("model budget exhausted".into()));
    }
    crate::capacity::allows(&wait.home, "mind.ask").map_err(GateError::Denied)?;
    let state = fs::read_to_string(wait.home.llm_state_path()).unwrap_or_default();
    if !wait.pin.is_empty() && !state.contains(&wait.pin) {
        return Err(GateError::Denied("model pin changed".into()));
    }
    Ok(())
}

impl ModelLock {
    fn acquire(home: &Home) -> Result<Self, GateError> {
        let path = home.model_lock_path();
        let wait = MODEL_WAIT.with(|slot| slot.borrow().clone());
        let started = clock_ms();
        loop {
            if let Some(wait) = &wait {
                recheck_wait(wait)?;
            } else if clock_ms().saturating_sub(started) >= 10_000 {
                return Err(GateError::Denied("mind is busy".into()));
            }
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut file) => {
                    let _ = writeln!(file, "{}", std::process::id());
                    if let Some(wait) = &wait {
                        recheck_wait(wait)?;
                        wait.budget
                            .fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                    }
                    return Ok(Self { path });
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                    if lock_stale(&path) {
                        let _ = fs::remove_file(&path);
                    }
                    // Wait without holding the model lock or any factory resource.
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                Err(err) => return Err(err.into()),
            }
        }
    }
}

impl Drop for ModelLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn lock_stale(path: &Path) -> bool {
    let Ok(raw) = fs::read_to_string(path) else {
        return true;
    };
    let Ok(pid) = raw.trim().parse::<i32>() else {
        return true;
    };
    unsafe { libc::kill(pid, 0) != 0 }
}

fn read_file(home: &Home, policy: &Policy, target: Option<&str>) -> Result<String, GateError> {
    if !policy.can_read("workspace") {
        return Err(GateError::Denied("workspace read is not allowed".into()));
    }
    let relative = workspace_relative(home, target)?;
    let mut file = crate::paths::open_read(&home.workspace_dir(), Path::new(&relative))
        .map_err(GateError::Denied)?;
    let mut text = String::new();
    use std::io::Read;
    file.read_to_string(&mut text)?;
    Ok(text)
}

fn workspace_relative(home: &Home, target: Option<&str>) -> Result<String, GateError> {
    let path = workspace_path(home, target)?;
    path.strip_prefix(home.workspace_dir())
        .map(|value| {
            let text = value.to_string_lossy().replace('\\', "/");
            if text.is_empty() {
                ".".into()
            } else {
                text
            }
        })
        .map_err(|_| GateError::Denied("path escapes the workspace".into()))
}

fn write_file(
    home: &Home,
    policy: &Policy,
    target: Option<&str>,
    text: Option<&str>,
) -> Result<String, GateError> {
    if !policy.can_write("workspace") {
        return Err(GateError::Denied("workspace write is not allowed".into()));
    }
    let path = workspace_path(home, target)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let relative = workspace_relative(home, target)?;
    let mut file = match crate::paths::open_write_new(&home.workspace_dir(), Path::new(&relative)) {
        Ok(file) => file,
        Err(_) if path.exists() => {
            crate::paths::open_write(&home.workspace_dir(), Path::new(&relative))
                .map_err(GateError::Denied)?
        }
        Err(err) => return Err(GateError::Denied(err)),
    };
    file.write_all(text.unwrap_or("").as_bytes())?;
    let read_ok = policy.can_read("workspace");
    let _ = crate::skillcheck::after_write(home, &path, text.unwrap_or(""), read_ok);
    Ok(format!("wrote {}", target.unwrap_or("")))
}

fn build_guest(
    home: &Home,
    policy: &Policy,
    target: Option<&str>,
    text: Option<&str>,
) -> Result<String, GateError> {
    if home.guest.is_some() {
        return Err(GateError::Denied(
            "a guest cannot build another agent".into(),
        ));
    }
    let name = target.ok_or_else(|| GateError::Denied("guest name is required".into()))?;
    if !valid_guest_name(name) {
        return Err(GateError::Denied("guest name is invalid".into()));
    }
    let job = text.unwrap_or("do the work the owner asks").trim();
    if job.is_empty() {
        return Err(GateError::Denied("guest job is required".into()));
    }
    let mut guests = refresh_guests(home)?;
    if guests.iter().any(|guest| guest.name == name && guest.alive) {
        return Err(GateError::Denied(format!(
            "guest {name} is already running"
        )));
    }
    let alive = guests.iter().filter(|guest| guest.alive).count();
    if alive >= policy.guests.max {
        return Err(GateError::Denied("guest limit reached".into()));
    }
    if policy.guest_subset().actions.is_empty() {
        return Err(GateError::Denied("guest has no effective actions".into()));
    }

    let agent_dir = home.agent_dir(name);
    let work_dir = home.root.join("workspace").join("agents").join(name);
    fs::create_dir_all(&agent_dir)?;
    fs::create_dir_all(&work_dir)?;
    fs::write(agent_dir.join("cwd"), b"")?;
    fs::write(agent_dir.join("job.txt"), job)?;
    fs::write(
        agent_dir.join("prompt.md"),
        format!(
            "You are the {name} agent of Useless OS.\n\
Your job: {job}\n\
You work only in your own folder. Home is that folder.\n\
You ask the body for typed actions. You do not ask for an interactive shell.\n\
You cannot run scripts or code. You cannot build other agents, store secrets, change policy, search or install packages, read the device log, or kill guests.\n\
The owning mind can ask you to work. The body can kill you.\n"
        ),
    )?;
    fs::write(
        agent_dir.join("policy.json"),
        serde_json::to_vec_pretty(&policy.guest_subset())?,
    )?;
    let _ = fs::remove_file(agent_dir.join("inbox"));
    let _ = fs::remove_file(agent_dir.join("outbox"));

    let exe = body_binary()?;
    let child = Command::new(exe)
        .arg("--home")
        .arg(&home.root)
        .arg("guest-serve")
        .arg(name)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    guests.retain(|guest| guest.name != name);
    guests.push(GuestRecord {
        name: name.to_string(),
        pid: child.id(),
        alive: true,
        job: job.to_string(),
        stopped: false,
    });
    home.save_guests(&guests)?;
    Ok(format!("built {name} pid {}", child.id()))
}

fn tell_guest(
    home: &Home,
    target: Option<&str>,
    text: Option<&str>,
    context: &crate::context::RequestContext,
) -> Result<String, GateError> {
    if home.guest.is_some() {
        return Err(GateError::Denied(
            "a guest cannot command another agent".into(),
        ));
    }
    let name = target.ok_or_else(|| GateError::Denied("guest name is required".into()))?;
    let message = text.unwrap_or("").trim();
    if message.is_empty() {
        return Err(GateError::Denied("guest message is required".into()));
    }
    let guests = refresh_guests(home)?;
    let guest = guests
        .iter()
        .find(|guest| guest.name == name)
        .ok_or_else(|| GateError::Denied(format!("guest {name} was not found")))?;
    if !guest.alive {
        return Err(GateError::Denied(format!("guest {name} is not running")));
    }
    let guest_home = Home::for_guest(&home.root, name);
    guest_home.ensure_layout()?;
    let guest_runtime = crate::runtime::Runtime::from_home(guest_home.clone(), home.root.clone())
        .for_request(
            crate::context::RequestContext::new(
                crate::context::Origin::Guest,
                crate::context::Actor::Guest(name.to_string()),
            )
            .with_parent(context.request_id.clone()),
        );
    let history = crate::mind::working_set(
        &crate::mind::load_history(&guest_home)
            .map_err(|err| GateError::Denied(err.to_string()))?,
    );
    let reply = crate::agent::turn(&guest_runtime, message, &history)
        .map_err(|err| GateError::Denied(err.to_string()))?;
    crate::mind::append_turn(&guest_home, message, &reply)
        .map_err(|err| GateError::Denied(err.to_string()))?;
    Ok(reply)
}

pub fn body_binary() -> Result<PathBuf, GateError> {
    if let Ok(path) = std::env::var("USELESS_BIN") {
        let path = PathBuf::from(path);
        if path.exists() {
            return Ok(path);
        }
    }
    let exe = std::env::current_exe()?;
    if exe.file_name().and_then(|name| name.to_str()) == Some("useless") {
        return Ok(exe);
    }
    let mut dir = exe.parent().map(Path::to_path_buf);
    for _ in 0..8 {
        let Some(current) = dir else { break };
        let candidate = current.join("useless");
        if candidate.exists() {
            return Ok(candidate);
        }
        dir = current.parent().map(Path::to_path_buf);
    }
    Err(GateError::Denied(
        "useless binary is not available to start a guest".into(),
    ))
}

fn valid_guest_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
}

fn list_guests(home: &Home) -> Result<String, GateError> {
    let guests = refresh_guests(home)?;
    let policy = load_vault_bundle(home)?.policy;
    let mut rows = Vec::new();
    for guest in guests {
        let guest_home = Home::for_guest(&home.root, &guest.name);
        let actions = crate::rights::effective(
            &guest_home,
            &policy.guest_subset(),
            crate::rights::Actor::Guest,
        )
        .allowed_actions;
        let timed_out =
            guest.stopped && !guest.alive || home.agent_dir(&guest.name).join("timeout").exists();
        let limits = crate::guestlimit::summary(&guest.name, actions, timed_out);
        rows.push(serde_json::json!({
            "name": guest.name,
            "pid": guest.pid,
            "alive": guest.alive,
            "job": guest.job,
            "stopped": guest.stopped,
            "limits": limits,
        }));
    }
    Ok(serde_json::to_string_pretty(&rows)?)
}

fn kill_guest(home: &Home, target: Option<&str>) -> Result<String, GateError> {
    let name = target.ok_or_else(|| GateError::Denied("guest name is required".into()))?;
    let mut guests = refresh_guests(home)?;
    let guest = guests
        .iter_mut()
        .find(|guest| guest.name == name)
        .ok_or_else(|| GateError::Denied(format!("guest {name} was not found")))?;
    if guest.alive {
        if !guest_pid_matches(guest.pid, name) {
            return Err(GateError::Denied(format!(
                "guest {name} pid is not the guest process"
            )));
        }
        unsafe {
            libc::kill(guest.pid as i32, libc::SIGTERM);
        }
        guest.alive = false;
    }
    guest.stopped = true;
    home.save_guests(&guests)?;
    Ok(format!("killed {name}"))
}

fn refresh_guests(home: &Home) -> Result<Vec<GuestRecord>, GateError> {
    let mut guests = home.load_guests()?;
    for guest in &mut guests {
        if guest.alive && (!pid_alive(guest.pid) || !guest_pid_matches(guest.pid, &guest.name)) {
            guest.alive = false;
        }
    }
    home.save_guests(&guests)?;
    Ok(guests)
}

fn pid_alive(pid: u32) -> bool {
    unsafe { libc::kill(pid as i32, 0) == 0 }
}

fn guest_pid_matches(pid: u32, name: &str) -> bool {
    let command = process_command(pid).unwrap_or_default();
    command.contains("guest-serve") && command.contains(name)
}

fn process_command(pid: u32) -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        let raw = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
        Some(String::from_utf8_lossy(&raw).replace('\0', " "))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let output = Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "command="])
            .output()
            .ok()?;
        Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }
}

pub fn revive_guests(home: &Home) -> Result<(), GateError> {
    let mut guests = home.load_guests()?;
    for guest in &mut guests {
        if guest.stopped {
            guest.alive = false;
            continue;
        }
        if pid_alive(guest.pid) && guest_pid_matches(guest.pid, &guest.name) {
            guest.alive = true;
            continue;
        }
        let exe = body_binary()?;
        let child = Command::new(exe)
            .arg("--home")
            .arg(&home.root)
            .arg("guest-serve")
            .arg(&guest.name)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        guest.pid = child.id();
        guest.alive = true;
        guest.stopped = false;
    }
    home.save_guests(&guests)?;
    Ok(())
}

fn pwd(home: &Home) -> Result<String, GateError> {
    let cwd = home.load_cwd()?;
    if cwd.is_empty() {
        Ok("/".into())
    } else {
        Ok(format!("/{cwd}"))
    }
}

fn list_dir(home: &Home, policy: &Policy, target: Option<&str>) -> Result<String, GateError> {
    if !policy.can_read("workspace") {
        return Err(GateError::Denied("workspace read is not allowed".into()));
    }
    let path = workspace_dir_path(home, target)?;
    if !path.is_dir() {
        return Err(GateError::Denied("path is not a directory".into()));
    }
    let mut names = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        names.push(entry.file_name().to_string_lossy().into_owned());
    }
    names.sort();
    if names.is_empty() {
        Ok("(empty)".into())
    } else {
        Ok(names.join("\n"))
    }
}

fn chdir(home: &Home, target: Option<&str>) -> Result<String, GateError> {
    let target = target.unwrap_or("home");
    if target == "home"
        || target == "~"
        || target == "/"
        || (target == "." && home.load_cwd()?.is_empty())
    {
        home.save_cwd("")?;
        return Ok("/".into());
    }
    let path = workspace_dir_path(home, Some(target))?;
    if !path.exists() {
        fs::create_dir_all(&path)?;
    }
    if !path.is_dir() {
        return Err(GateError::Denied("path is not a directory".into()));
    }
    let cwd = relative_cwd(home, &path)?;
    home.save_cwd(&cwd)?;
    pwd(home)
}

fn read_time() -> Result<String, GateError> {
    Ok(serde_json::to_string_pretty(&crate::observe::time_status())?)
}

fn read_health() -> Result<String, GateError> {
    Ok(serde_json::to_string_pretty(
        &crate::observe::health_status(),
    )?)
}

fn read_disk(home: &Home, policy: &Policy, target: Option<&str>) -> Result<String, GateError> {
    if !policy.can_read("workspace") {
        return Err(GateError::Denied("workspace read is not allowed".into()));
    }
    let path = workspace_dir_path(home, target)?;
    if !path.exists() {
        return Err(GateError::Denied("path was not found".into()));
    }
    let relative = if path == home.workspace_dir() {
        "/".into()
    } else {
        relative_cwd(home, &path)?
    };
    let status = crate::observe::disk_status(&home.workspace_dir(), &path, &relative)
        .map_err(GateError::Denied)?;
    Ok(serde_json::to_string_pretty(&status)?)
}

fn read_net_status() -> Result<String, GateError> {
    Ok(serde_json::to_string_pretty(&crate::observe::net_status())?)
}

fn list_proc(home: &Home) -> Result<String, GateError> {
    if let Some(name) = &home.guest {
        return Ok(serde_json::to_string_pretty(&serde_json::json!({
            "body": "useless",
            "role": "guest",
            "name": name,
            "processes": crate::observe::process_list(),
        }))?);
    }
    let guests = refresh_guests(home)?;
    Ok(serde_json::to_string_pretty(&serde_json::json!({
        "body": "useless",
        "role": "owner",
        "guests": guests,
        "processes": crate::observe::process_list(),
    }))?)
}

fn read_connections() -> Result<String, GateError> {
    Ok(serde_json::to_string_pretty(&crate::observe::connections())?)
}

fn list_services() -> Result<String, GateError> {
    Ok(serde_json::to_string_pretty(
        &crate::observe::service_list(),
    )?)
}

fn service_status(target: Option<&str>) -> Result<String, GateError> {
    let name = target.ok_or_else(|| GateError::Denied("service name is required".into()))?;
    let status = crate::observe::service_status(name).map_err(GateError::Denied)?;
    Ok(serde_json::to_string_pretty(&status)?)
}

fn flipper_call(
    home: &Home,
    run: impl FnOnce() -> Result<String, String>,
) -> Result<String, GateError> {
    if home.guest.is_some() {
        return Err(GateError::Denied("a guest cannot control a Flipper".into()));
    }
    run().map_err(GateError::Denied)
}

fn device_call(
    home: &Home,
    run: impl FnOnce() -> Result<String, String>,
) -> Result<String, GateError> {
    if home.guest.is_some() {
        return Err(GateError::Denied(
            "a guest cannot list host devices or events".into(),
        ));
    }
    run().map_err(GateError::Denied)
}

fn owner_world(
    home: &Home,
    run: impl FnOnce() -> Result<String, String>,
) -> Result<String, GateError> {
    if home.guest.is_some() {
        return Err(GateError::Denied(
            "a guest cannot run that device world action".into(),
        ));
    }
    run().map_err(GateError::Denied)
}

fn list_users(home: &Home) -> Result<String, GateError> {
    if home.guest.is_some() {
        return Err(GateError::Denied("a guest cannot list users".into()));
    }
    Ok(serde_json::to_string_pretty(&crate::observe::user_list())?)
}

fn read_machine_log(home: &Home, target: Option<&str>) -> Result<String, GateError> {
    if home.guest.is_some() {
        return Err(GateError::Denied(
            "a guest cannot read the machine log".into(),
        ));
    }
    let count = target
        .unwrap_or("20")
        .parse::<usize>()
        .unwrap_or(20)
        .clamp(1, 50);
    Ok(crate::observe::machine_log(count))
}

fn read_log(home: &Home, target: Option<&str>) -> Result<String, GateError> {
    if home.guest.is_some() {
        return Err(GateError::Denied(
            "a guest cannot read the device log".into(),
        ));
    }
    let count = target
        .unwrap_or("20")
        .parse::<usize>()
        .unwrap_or(20)
        .clamp(1, 50);
    let raw = fs::read_to_string(home.audit_path()).unwrap_or_default();
    let lines: Vec<&str> = raw.lines().filter(|line| !line.trim().is_empty()).collect();
    let start = lines.len().saturating_sub(count);
    if lines[start..].is_empty() {
        Ok("(none)".into())
    } else {
        Ok(lines[start..].join("\n"))
    }
}

fn stat_file(home: &Home, policy: &Policy, target: Option<&str>) -> Result<String, GateError> {
    if !policy.can_read("workspace") {
        return Err(GateError::Denied("workspace read is not allowed".into()));
    }
    let path = workspace_path(home, target)?;
    if !path.exists() {
        return Err(GateError::Denied("path was not found".into()));
    }
    let relative = relative_cwd(home, &path).unwrap_or_else(|_| target.unwrap_or("").into());
    let status = crate::observe::file_stat(&path, &relative).map_err(GateError::Denied)?;
    Ok(serde_json::to_string_pretty(&status)?)
}

fn pack_file(
    home: &Home,
    policy: &Policy,
    target: Option<&str>,
    text: Option<&str>,
) -> Result<String, GateError> {
    if !policy.can_read("workspace") || !policy.can_write("workspace") {
        return Err(GateError::Denied("workspace pack is not allowed".into()));
    }
    let source = workspace_dir_path(home, target)?;
    if !source.is_dir() {
        return Err(GateError::Denied("path is not a directory".into()));
    }
    let archive_name = text
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| GateError::Denied("archive name is required".into()))?;
    let archive = workspace_join(home, archive_name)?;
    crate::archive::pack(&source, &archive).map_err(GateError::Denied)?;
    Ok(format!(
        "packed {} to {archive_name}",
        target.unwrap_or(".")
    ))
}

fn unpack_file(
    home: &Home,
    policy: &Policy,
    target: Option<&str>,
    text: Option<&str>,
) -> Result<String, GateError> {
    if !policy.can_read("workspace") || !policy.can_write("workspace") {
        return Err(GateError::Denied("workspace unpack is not allowed".into()));
    }
    let archive = workspace_path(home, target)?;
    if !archive.is_file() {
        return Err(GateError::Denied("path is not a file".into()));
    }
    let dest_name = text
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.to_string())
        .unwrap_or_else(|| {
            crate::archive::default_unpack_dir(&archive)
                .to_string_lossy()
                .into_owned()
        });
    let dest = workspace_join(home, &dest_name)?;
    crate::archive::unpack(&archive, &dest).map_err(GateError::Denied)?;
    Ok(format!("unpacked {} to {dest_name}", target.unwrap_or("")))
}

fn search_package(home: &Home, policy: &Policy, target: Option<&str>) -> Result<String, GateError> {
    if home.guest.is_some() {
        return Err(GateError::Denied(
            "a guest cannot search or install packages".into(),
        ));
    }
    let name = target.ok_or_else(|| GateError::Denied("package name is required".into()))?;
    let preview = crate::pkg::search(policy, name).map_err(GateError::Denied)?;
    Ok(serde_json::to_string_pretty(&preview)?)
}

fn install_package(
    home: &Home,
    policy: &Policy,
    target: Option<&str>,
) -> Result<String, GateError> {
    if home.guest.is_some() {
        return Err(GateError::Denied(
            "a guest cannot search or install packages".into(),
        ));
    }
    let name = target.ok_or_else(|| GateError::Denied("package name is required".into()))?;
    if home.root.join("pkg.stub").exists() {
        let path = home.root.join("pkg.effects");
        let count = fs::read_to_string(&path)
            .ok()
            .and_then(|raw| raw.trim().parse::<u32>().ok())
            .unwrap_or(0)
            + 1;
        fs::write(&path, format!("{count}\n"))?;
        return Ok(format!("installed {name} from stub"));
    }
    let preview = crate::pkg::install(policy, name).map_err(GateError::Denied)?;
    Ok(serde_json::to_string_pretty(&preview)?)
}

fn fetch_url(policy: &Policy, target: Option<&str>) -> Result<String, GateError> {
    let raw = target.ok_or_else(|| GateError::Denied("url is required".into()))?;
    let url = parse_fetch_url(raw)?;
    if !policy.allows_host(&url.host) {
        return Err(GateError::Denied(format!(
            "host {} is not allowed",
            url.host
        )));
    }
    let output = Command::new("curl")
        .arg("-fsSL")
        .arg("--max-time")
        .arg("20")
        .arg("--max-filesize")
        .arg("1048576")
        .arg(&url.href)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(GateError::Denied(format!("fetch failed: {}", err.trim())));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

struct FetchUrl {
    href: String,
    host: String,
}

fn parse_fetch_url(raw: &str) -> Result<FetchUrl, GateError> {
    let href = raw.trim();
    let rest = href
        .strip_prefix("https://")
        .or_else(|| href.strip_prefix("http://"))
        .ok_or_else(|| GateError::Denied("url must be http or https".into()))?;
    let hostport = rest.split('/').next().unwrap_or("");
    let host = hostport.split('@').next_back().unwrap_or("");
    let host = host.split(':').next().unwrap_or("");
    if host.is_empty() || host.contains("..") {
        return Err(GateError::Denied("url host is invalid".into()));
    }
    Ok(FetchUrl {
        href: href.to_string(),
        host: host.to_string(),
    })
}

fn workspace_path(home: &Home, target: Option<&str>) -> Result<PathBuf, GateError> {
    let target = target.ok_or_else(|| GateError::Denied("path is required".into()))?;
    workspace_join(home, target)
}

fn workspace_dir_path(home: &Home, target: Option<&str>) -> Result<PathBuf, GateError> {
    match target {
        None | Some("") | Some(".") => workspace_join(home, "."),
        Some(value) => workspace_join(home, value),
    }
}

fn workspace_join(home: &Home, target: &str) -> Result<PathBuf, GateError> {
    if target == "home" || target == "~" || target == "/" {
        return Ok(home.workspace_dir());
    }
    if target.starts_with('/') {
        return Err(GateError::Denied("path escapes the workspace".into()));
    }
    let cwd = home.load_cwd()?;
    let relative = if target == "." {
        if cwd.is_empty() {
            ".".to_string()
        } else {
            cwd
        }
    } else if cwd.is_empty() {
        target.to_string()
    } else {
        format!("{cwd}/{target}")
    };
    if relative == "." {
        return Ok(home.workspace_dir());
    }
    crate::paths::confined_join(&home.workspace_dir(), Path::new(&relative))
        .map_err(|_| GateError::Denied("path escapes the workspace".into()))
}

fn relative_cwd(home: &Home, path: &Path) -> Result<String, GateError> {
    let relative = path
        .strip_prefix(home.workspace_dir())
        .map_err(|_| GateError::Denied("path escapes the workspace".into()))?;
    Ok(relative.to_string_lossy().replace('\\', "/"))
}

fn model_decision(
    home: &Home,
    context: &crate::context::RequestContext,
    action: &str,
    target: Option<&str>,
) -> Result<(), String> {
    if matches!(
        context.origin,
        crate::context::Origin::Direct
            | crate::context::Origin::System
            | crate::context::Origin::A2c
    ) {
        return Ok(());
    }
    if crate::agentjob::handles(action)
        || crate::factory::DELEGATED.contains(&action)
        || matches!(action, "watch.rehearse" | "factory.plan")
    {
        return Ok(());
    }
    if matches!(
        action,
        "caller.add"
            | "caller.list"
            | "caller.revoke"
            | "auth.enable"
            | "secret.store"
            | "script.run"
            | "code.run"
            | "code.write"
    ) {
        return Err(format!("{action} is direct-operator only"));
    }
    if matches!(action, "llm.configure" | "llm.probe")
        && matches!(context.actor, crate::context::Actor::Named(_))
    {
        return Err("named callers cannot configure the provider".into());
    }
    if matches!(action, "llm.configure" | "llm.probe")
        && matches!(
            context.origin,
            crate::context::Origin::OwnerChat | crate::context::Origin::Direct
        )
    {
        return Ok(());
    }
    if action == "secret.ask"
        && !crate::secret::surface_mode()
        && !matches!(context.origin, crate::context::Origin::Direct)
    {
        return Err("secret.ask is direct-operator only".into());
    }
    if action == "file.write" {
        if let Ok(path) = workspace_path(home, target) {
            if path.exists() {
                return Err(
                    "{\"status\":\"approval_required\",\"action\":\"file.write\"}".to_string(),
                );
            }
        }
        return Ok(());
    }
    if action == "pkg.install" && matches!(context.origin, crate::context::Origin::OwnerChat) {
        let name = target.unwrap_or("").trim();
        if name.is_empty() {
            return Err("package name is required".into());
        }
        let actor = match &context.actor {
            crate::context::Actor::Named(id) => id.clone(),
            _ => "owner".into(),
        };
        let policy_hash = load_vault_bundle(home)
            .map(|bundle| bundle.policy_hash)
            .unwrap_or_default();
        let pending = crate::approval::create(
            home,
            &context.request_id,
            &actor,
            name,
            if home.root.join("pkg.stub").exists() {
                "stub"
            } else {
                "Debian"
            },
            "1.0",
            &policy_hash,
        )?;
        return Err(format!(
            "{{\"status\":\"approval_required\",\"action\":\"pkg.install\",\"pending_id\":\"{}\",\"package\":\"{}\",\"version\":\"{}\",\"archive\":\"{}\"}}",
            pending.id, pending.package, pending.version, pending.archive
        ));
    }
    if matches!(
        action,
        "pkg.install"
            | "file.delete"
            | "file.move"
            | "dir.delete"
            | "mail.send"
            | "mail.delete"
            | "wifi.join"
            | "net.fetch"
            | "browse.open"
            | "media.show"
            | "peer.tell"
            | "guest.build"
            | "guest.spawn"
            | "guest.kill"
            | "guest.tell"
            | "agent.deploy"
            | "agent.stop"
            | "agent.restart"
            | "agent.remove"
            | "cam.snap"
            | "screen.snap"
            | "audio.play"
    ) {
        return Err(format!(
            "{{\"status\":\"approval_required\",\"action\":\"{action}\"}}"
        ));
    }
    if action.ends_with(".read")
        || action.ends_with(".list")
        || action.ends_with(".find")
        || action.ends_with(".status")
        || action.ends_with(".pwd")
        || matches!(
            action,
            "dir.chdir"
                | "dir.make"
                | "file.append"
                | "file.stat"
                | "skill.read"
                | "self.read"
                | "prompt.read"
                | "mind.ask"
                | "health.read"
                | "time.read"
                | "capacity.read"
                | "disk.read"
                | "agent.list"
                | "agent.status"
                | "agent.logs"
        )
    {
        return Ok(());
    }
    if matches!(
        action,
        "file.copy"
            | "file.pack"
            | "file.unpack"
            | "file.download"
            | "dir.copy"
            | "memory.write"
            | "memory.forget"
            | "world.write"
            | "world.forget"
            | "remind.set"
            | "remind.cancel"
            | "calendar.add"
            | "calendar.cancel"
            | "pkg.search"
    ) {
        return Ok(());
    }
    Err(format!("{action} is not classified for a model request"))
}

fn model_execution_denied(context: &crate::context::RequestContext, action: &str) -> bool {
    if crate::factory::OPERATOR_ACTIONS.contains(&action) {
        return context.origin != crate::context::Origin::Direct
            || context.actor != crate::context::Actor::Operator;
    }
    if crate::factory::mutates(action) && !crate::factory::DELEGATED.contains(&action) {
        return !matches!(
            context.origin,
            crate::context::Origin::Direct | crate::context::Origin::A2c
        );
    }
    if action != "script.run" && action != "code.run" {
        return false;
    }
    !matches!(context.origin, crate::context::Origin::Direct)
}

fn reason_code(detail: &str) -> &'static str {
    match detail {
        "ok" => "ok",
        "denied" => "denied",
        "not_available" => "not_available",
        "not_in_policy" => "not_in_policy",
        "capacity" => "capacity",
        "channel" => "channel",
        "guest_ceiling" => "guest_ceiling",
        "handler_error" => "handler_error",
        "approval_required" => "approval_required",
        "provisioning" => "provisioning",
        _ => "denied",
    }
}

fn state_change(action: &str) -> bool {
    crate::factory::mutates(action)
        || action.ends_with(".write")
        || action.ends_with(".append")
        || action.ends_with(".delete")
        || action.ends_with(".install")
        || action.ends_with(".join")
        || matches!(
            action,
            "file.copy"
                | "file.move"
                | "file.pack"
                | "file.unpack"
                | "dir.make"
                | "dir.copy"
                | "guest.build"
                | "guest.spawn"
                | "guest.kill"
                | "agent.deploy"
                | "agent.stop"
                | "agent.restart"
                | "agent.remove"
                | "secret.store"
                | "mail.send"
                | "mail.setup"
        )
}

fn audit_record(
    home: &Home,
    action: &str,
    decision: &str,
    detail: &str,
    context: &crate::context::RequestContext,
    policy_hash: &str,
    elapsed_ms: u64,
) -> Result<(), GateError> {
    if home.root.join("audit.fail").exists() || std::env::var_os("USELESS_AUDIT_FAIL").is_some() {
        return Err(GateError::Denied("audit write failed".into()));
    }
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(home.audit_path())?;
    let actor = crate::caller::current_caller().unwrap_or_else(|| match &context.actor {
        crate::context::Actor::Named(id) => id.clone(),
        crate::context::Actor::Guest(name) => name.clone(),
        _ => "owner".into(),
    });
    let utc_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let reason = reason_code(detail);
    let line = serde_json::json!({
        "version": 2,
        "utc_ms": utc_ms,
        "request_id": context.request_id,
        "parent_request_id": context.parent_request_id,
        "actor_id": actor,
        "origin": format!("{:?}", context.origin).to_ascii_lowercase(),
        "task_id": context.task_id,
        "action": action,
        "decision": decision,
        "status": decision,
        "reason": reason,
        "detail": reason,
        "policy_hash": policy_hash,
        "elapsed_ms": elapsed_ms,
    });
    writeln!(file, "{line}")?;
    Ok(())
}

pub fn install_vault(home: &Home, bundle: &Bundle, trusted_dir: &Path) -> Result<(), GateError> {
    fs::write(home.vault_dir().join("prompt.md"), &bundle.prompt)?;
    fs::write(home.vault_dir().join("policy.json"), &bundle.policy_raw)?;
    crate::skills::install_pack(trusted_dir, &home.vault_dir())
        .map_err(|err| GateError::Denied(err.to_string()))?;
    install_llm(home, bundle, trusted_dir)?;
    fs::write(home.vault_dir().join("bundle.hash"), &bundle.bundle_hash)?;
    Ok(())
}

pub fn install_llm(home: &Home, bundle: &Bundle, trusted_dir: &Path) -> Result<(), GateError> {
    fs::write(home.vault_dir().join("llm.json"), &bundle.llm_raw)?;
    if !llm::weightless_driver(&bundle.llm.driver) {
        let source = llm::verify_model(trusted_dir, &bundle.llm)?;
        let dest = llm::confined_model_path(&home.vault_dir(), &bundle.llm.model.file)?;
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(&source, &dest)?;
        llm::forget_hash_cache(&dest);
        let copied = llm::hash_file(&dest)?;
        if copied != bundle.model_hash {
            return Err(GateError::Denied(
                "vault model hash does not match the verified bundle".into(),
            ));
        }
    }
    let state = LlmState {
        driver: bundle.llm.driver.clone(),
        model: bundle.llm.model.name.clone(),
        model_hash: bundle.model_hash.clone(),
        manifest_hash: bundle.llm_hash.clone(),
    };
    fs::write(home.llm_state_path(), serde_json::to_vec_pretty(&state)?)?;
    Ok(())
}

pub fn load_vault_bundle(home: &Home) -> Result<Bundle, GateError> {
    crate::bundle::load_unsigned(&home.vault_dir())
        .map_err(|err| GateError::Denied(err.to_string()))
}
