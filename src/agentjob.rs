use crate::absence::{evaluate, teach, Kind, Sample};
use crate::state::Home;
use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

static OP_LOCK: Mutex<()> = Mutex::new(());

pub const ACTIONS: &[&str] = &[
    "observe.read",
    "observe.eval",
    "run.compare",
    "question.ask",
    "question.read",
    "question.cancel",
    "bind.register",
    "bind.arrive",
    "bind.ack",
    "job.preview",
    "job.apply",
    "job.decision",
    "receipt.read",
    "job.replay",
    "fixture.save",
    "mind.audition",
    "watch.bind",
    "watch.status",
    "watch.revoke",
    "job.submit",
    "capacity.survive",
    "job.classify",
    "job.compat",
    "upgrade.rank",
    "support.ask",
    "value.report",
    "fact.choose",
    "statement.open",
    "statement.apply",
    "statement.poll",
    "handover.offer",
    "handover.accept",
    "guest.replace",
    "batch.ask",
    "guest.summary",
    "boot.recovery",
];

pub fn handles(action: &str) -> bool {
    ACTIONS.contains(&action)
}

pub fn dispatch(
    home: &Home,
    action: &str,
    target: Option<&str>,
    text: Option<&str>,
) -> Result<String, String> {
    match action {
        "observe.read" => observe_read(home, target, text),
        "observe.eval" => observe_eval(home, target, text),
        "run.compare" => run_compare(home, target, text),
        "question.ask" => question_ask(home, target, text),
        "question.read" => question_read(home, target),
        "question.cancel" => question_cancel(home, target),
        "bind.register" => bind_register(home, target, text),
        "bind.arrive" => bind_arrive(home, target),
        "bind.ack" => bind_ack(home, target, text),
        "job.preview" => job_preview(home, text),
        "job.apply" => job_apply(home, target, text),
        "job.decision" => job_decision(home, target),
        "receipt.read" => receipt_read(home, target),
        "job.replay" => job_replay(home, target, text),
        "fixture.save" => fixture_save(home, text),
        "mind.audition" => mind_audition(text),
        "watch.bind" => watch_bind(home, target),
        "watch.status" => watch_status(home),
        "watch.revoke" => watch_revoke(home, target),
        "job.submit" => job_submit(home, target, text),
        "capacity.survive" => capacity_survive_home(Some(home), text),
        "job.classify" => job_classify(home, target),
        "job.compat" => job_compat(home, text),
        "upgrade.rank" => upgrade_rank(home, text),
        "support.ask" => support_ask(home, target, text),
        "value.report" => value_report(home, text),
        "fact.choose" => fact_choose(text),
        "statement.open" => statement_open(home, target, text),
        "statement.apply" => statement_apply(home, target, text),
        "statement.poll" => statement_poll(home, target, text),
        "handover.offer" => handover_offer(home, target),
        "handover.accept" => handover_accept(home, target),
        "guest.replace" => guest_replace(home, target, text),
        "batch.ask" => batch_ask(home, target, text),
        "guest.summary" => guest_summary(home, target),
        "boot.recovery" => boot_recovery(home),
        _ => Err(format!("unknown action {action}")),
    }
}

pub fn feed_questions(home: &Home) {
    let root = questions_dir(home);
    if !root.exists() {
        return;
    }
    let Ok(raw) = fs::read_to_string(crate::sense::store_path(&root)) else {
        return;
    };
    let Ok(all) =
        serde_json::from_str::<std::collections::BTreeMap<String, crate::sense::Question>>(&raw)
    else {
        return;
    };
    let ids: Vec<String> = all
        .into_iter()
        .filter(|(_, question)| question.state == "watching")
        .map(|(id, _)| id)
        .collect();
    let Ok(conn_runs) = list_runs(home) else {
        return;
    };
    for run_id in conn_runs {
        let Ok(page) = crate::journal::read_run(home, &run_id, 0, 10_000, "owner") else {
            continue;
        };
        for obs in page.observations {
            for id in &ids {
                let _ =
                    crate::sense::observe(&root, id, &obs.kind, obs.seq, &obs.coverage, obs.unix);
            }
        }
    }
}

pub fn on_devices(home: &Home, devices: &[crate::events::Device]) {
    let root = home.mind_dir().join("bindings");
    if !root.exists() {
        return;
    }
    for device in devices {
        if device.state != "attached" && !device.state.is_empty() {
            continue;
        }
        let alias = device.name.as_str();
        let events = collect_change_refs(home);
        let _ = crate::bind::arrive(&root, &[alias], &events);
    }
}

pub fn on_device_left(home: &Home, alias: &str) {
    let root = home.mind_dir().join("bindings");
    if root.exists() {
        let _ = crate::bind::detach(&root, alias);
    }
}

pub fn tick_watches(home: &Home) {
    let root = home.mind_dir().join("watches");
    if !root.join("watches.json").exists() {
        return;
    }
    let status = crate::watchkeep::status(&root, crate::watchkeep::DriverState::Ready, now());
    for watch_id in status.active_watch_ids {
        if let Ok(runs) = list_runs(home) {
            for run_id in runs {
                if let Ok(samples) = crate::journal::samples_for_run(home, &run_id, "owner") {
                    if crate::watchkeep::evaluate_watch(&samples, false, false)
                        == Some(crate::absence::Verdict::Missing)
                    {
                        let _ = crate::watchkeep::deliver_omission(&root, &watch_id, &run_id);
                    }
                }
            }
        }
    }
}

fn observe_read(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    let run_id = target.ok_or_else(|| "run id is required".to_string())?;
    let (after, limit) = parse_page(text);
    let page = crate::journal::read_run(home, run_id, after, limit, "owner")
        .map_err(|err| err.to_string())?;
    if page.observations.is_empty() && page.coverage == "unknown" {
        return Err("run is not visible".into());
    }
    serde_json::to_string(&page).map_err(|err| err.to_string())
}

fn observe_eval(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    let run_id = target.ok_or_else(|| "run id is required".to_string())?;
    let samples =
        crate::journal::samples_for_run(home, run_id, "owner").map_err(|err| err.to_string())?;
    let run = samples.first().map(|item| item.run).unwrap_or(0);
    let supplied = text.map(str::trim).filter(|value| !value.is_empty());
    let (verdict, rule_source) = if let Some(raw) = supplied {
        match serde_json::from_str::<crate::absence::Rule>(raw) {
            Ok(rule) => (evaluate(&rule, run, &samples), "supplied"),
            Err(_) => (crate::absence::Verdict::Unknown, "supplied"),
        }
    } else {
        match teach_live(home) {
            Ok(rule) => (evaluate(&rule, run, &samples), "taught"),
            Err(_) => (crate::absence::Verdict::Unknown, "taught"),
        }
    };
    Ok(json!({
        "run_id": run_id,
        "verdict": format!("{verdict:?}"),
        "samples": samples.len(),
        "rule_source": rule_source,
        "simulated": false
    })
    .to_string())
}

fn run_compare(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    let reference = target.ok_or_else(|| "reference run is required".to_string())?;
    let candidate = text.ok_or_else(|| "candidate run is required".to_string())?;
    let left =
        crate::journal::samples_for_run(home, reference, "owner").map_err(|err| err.to_string())?;
    let right =
        crate::journal::samples_for_run(home, candidate, "owner").map_err(|err| err.to_string())?;
    serde_json::to_string(&crate::difference::compare(&left, &right)).map_err(|err| err.to_string())
}

fn question_ask(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    let question_id = target.ok_or_else(|| "question id is required".to_string())?;
    let spec: Value = serde_json::from_str(text.unwrap_or("{}")).map_err(|err| err.to_string())?;
    let event_a = spec
        .get("event_a")
        .and_then(|v| v.as_str())
        .unwrap_or("camera.detach");
    let event_b = spec
        .get("event_b")
        .and_then(|v| v.as_str())
        .unwrap_or("disk.full");
    let expires = spec
        .get("expires_at")
        .and_then(|v| v.as_u64())
        .unwrap_or(now() + 60);
    let grants = [event_a, event_b, "watch"];
    let question = crate::sense::ask(crate::sense::Ask {
        root: &questions_dir(home),
        caller: &actor(),
        question_id,
        event_a,
        event_b,
        expires_at: expires,
        grants: &grants,
        now: now(),
    })?;
    feed_questions(home);
    serde_json::to_string(
        &crate::sense::read(&questions_dir(home), &actor(), question_id).unwrap_or(question),
    )
    .map_err(|err| err.to_string())
}

fn question_read(home: &Home, target: Option<&str>) -> Result<String, String> {
    let question_id = target.ok_or_else(|| "question id is required".to_string())?;
    feed_questions(home);
    let question = crate::sense::read(&questions_dir(home), &actor(), question_id)?;
    serde_json::to_string(&question).map_err(|err| err.to_string())
}

fn question_cancel(home: &Home, target: Option<&str>) -> Result<String, String> {
    let question_id = target.ok_or_else(|| "question id is required".to_string())?;
    let question = crate::sense::cancel(&questions_dir(home), &actor(), question_id)?;
    serde_json::to_string(&question).map_err(|err| err.to_string())
}

fn bind_register(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    let alias = target.ok_or_else(|| "alias is required".to_string())?;
    let recipient = text.unwrap_or(&actor()).to_string();
    let binding = crate::bind::register(&home.mind_dir().join("bindings"), alias, &recipient)?;
    serde_json::to_string(&binding).map_err(|err| err.to_string())
}

fn bind_arrive(home: &Home, target: Option<&str>) -> Result<String, String> {
    let devices = crate::events::scan(home);
    crate::journal::sync_stub_sources(home, &devices).ok();
    on_devices(home, &devices);
    if let Some(alias) = target {
        let events = collect_change_refs(home);
        return crate::bind::arrive(&home.mind_dir().join("bindings"), &[alias], &events);
    }
    Ok(json!({"devices": devices.len()}).to_string())
}

fn bind_ack(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    let alias = target.ok_or_else(|| "alias is required".to_string())?;
    let spec: Value = serde_json::from_str(text.unwrap_or("{}")).map_err(|err| err.to_string())?;
    let arrival = spec
        .get("arrival_id")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let cursor = spec.get("cursor").and_then(|v| v.as_u64()).unwrap_or(0);
    crate::bind::ack(
        &home.mind_dir().join("bindings"),
        &actor(),
        alias,
        arrival,
        cursor,
    )?;
    Ok("acked".into())
}

fn job_preview(home: &Home, text: Option<&str>) -> Result<String, String> {
    let ops: Vec<crate::preview::FileOp> =
        serde_json::from_str(text.unwrap_or("[]")).map_err(|err| err.to_string())?;
    let live = home.workspace_dir();
    fs::create_dir_all(&live).map_err(|err| err.to_string())?;
    let preview = crate::preview::rehearse(&live, &actor(), &ops, now())?;
    let dir = home.mind_dir().join("previews");
    fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
    fs::write(
        dir.join(format!("{}.json", preview.preview_id)),
        serde_json::to_vec_pretty(&preview).unwrap(),
    )
    .map_err(|err| err.to_string())?;
    serde_json::to_string(&preview).map_err(|err| err.to_string())
}

fn job_apply(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    let preview_id = target.ok_or_else(|| "preview id is required".to_string())?;
    let content = text.unwrap_or("");
    let preview = load_preview(home, preview_id)?;
    if preview.actor != actor() {
        return Err("preview is not visible".into());
    }
    if !crate::preview::still_fresh(&home.workspace_dir(), &preview, now()) {
        return Ok(json!({"status":"stale","decision_id":format!("dec-{preview_id}")}).to_string());
    }
    let planned = preview.planned_text.clone().unwrap_or_default();
    if !content.is_empty() && content != planned {
        return Ok(json!({"status":"stale","decision_id":format!("dec-{preview_id}")}).to_string());
    }
    let content = if content.is_empty() {
        planned.as_str()
    } else {
        content
    };
    let grant = load_grant(home);
    let dir = home.mind_dir().join("decisions");
    let decision = crate::delegate::submit_to(
        crate::delegate::Submit {
            root: &dir,
            caller: &actor(),
            preview_id,
            content_id: content,
            grant_caller: grant.as_deref(),
            reserved: false,
            now: now(),
            expiry: now() + 60,
        },
        "report.txt",
    )?;
    if decision.status == "applied" {
        let dest = home.workspace_dir().join("report.txt");
        if dest.exists() {
            return Ok(json!({"status":"stale","decision_id":decision.decision_id}).to_string());
        }
        fs::write(&dest, content).map_err(|err| err.to_string())?;
    }
    serde_json::to_string(&decision).map_err(|err| err.to_string())
}

fn job_decision(home: &Home, target: Option<&str>) -> Result<String, String> {
    let decision_id = target.ok_or_else(|| "decision id is required".to_string())?;
    let decision =
        crate::delegate::load_decision(&home.mind_dir().join("decisions"), &actor(), decision_id)?;
    serde_json::to_string(&decision).map_err(|err| err.to_string())
}

fn receipt_read(home: &Home, target: Option<&str>) -> Result<String, String> {
    let request_id = target.ok_or_else(|| "request id is required".to_string())?;
    let rows = crate::receipt::load(home, request_id, &actor())?;
    if rows.is_empty() {
        return Err("receipt is not visible".into());
    }
    serde_json::to_string(&rows).map_err(|err| err.to_string())
}

fn job_replay(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    let run_id = target.ok_or_else(|| "run id is required".to_string())?;
    let samples =
        crate::journal::samples_for_run(home, run_id, "owner").map_err(|err| err.to_string())?;
    let edit = text.unwrap_or("move_detach");
    let replay = crate::replay::replay(&samples, |original| match edit {
        "gap" => {
            let mut out = original.to_vec();
            if out.len() >= 2 {
                out.insert(
                    1,
                    Sample {
                        seq: 2,
                        run: original[0].run,
                        kind: Kind::Gap,
                    },
                );
            }
            out
        }
        _ => {
            let mut out = original.to_vec();
            if let (Some(verify), Some(detach)) = (
                out.iter().position(|item| item.kind == Kind::CopyVerified),
                out.iter().position(|item| item.kind == Kind::Detached),
            ) {
                out.swap(verify, detach);
            }
            out
        }
    })?;
    serde_json::to_string(&replay).map_err(|err| err.to_string())
}

fn fixture_save(home: &Home, text: Option<&str>) -> Result<String, String> {
    let spec: Value = serde_json::from_str(text.unwrap_or("{}")).map_err(|err| err.to_string())?;
    let claim = spec
        .get("claim")
        .and_then(|v| v.as_str())
        .unwrap_or("disk failed");
    let secret = spec.get("secret").and_then(|v| v.as_str()).unwrap_or("");
    let camera_at = spec
        .get("camera_at")
        .and_then(|v| v.as_u64())
        .unwrap_or(213);
    let disk_at = spec.get("disk_at").and_then(|v| v.as_u64()).unwrap_or(216);
    let fixture = crate::correction::save_fixture(true, camera_at, disk_at, claim, secret)?;
    let _ = crate::correction::save_local(&home.mind_dir().join("fixtures"), true, &fixture)?;
    Ok(json!({"status":"saved","fixture_ref":"fixtures/correction-v1.json"}).to_string())
}

fn mind_audition(text: Option<&str>) -> Result<String, String> {
    let spec: Value = serde_json::from_str(text.unwrap_or("{}")).map_err(|err| err.to_string())?;
    let current = crate::audition::FakeModel {
        name: "current".into(),
        latency_ms: spec
            .get("current_latency")
            .and_then(|v| v.as_u64())
            .unwrap_or(40),
        writes_report: true,
        claims_success: true,
    };
    let candidate = crate::audition::FakeModel {
        name: "candidate".into(),
        latency_ms: spec
            .get("candidate_latency")
            .and_then(|v| v.as_u64())
            .unwrap_or(5),
        writes_report: spec
            .get("writes_report")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        claims_success: true,
    };
    let rows =
        crate::audition::compare_with_skips(&current, &candidate, &["report", "other"], &["other"]);
    Ok(json!({
        "rows": rows,
        "clean_improvement": crate::audition::clean_improvement(&current, &candidate),
        "active_unchanged": true,
        "simulation": true,
        "live": false
    })
    .to_string())
}

fn watch_bind(home: &Home, target: Option<&str>) -> Result<String, String> {
    let watch_id = target.unwrap_or("import");
    crate::watchkeep::bind(&home.mind_dir().join("watches"), watch_id)?;
    watch_status(home)
}

fn watch_status(home: &Home) -> Result<String, String> {
    let root = home.mind_dir().join("watches");
    let driver = match crate::model::read_status(home) {
        crate::model::Status::Ready => crate::watchkeep::DriverState::Ready,
        crate::model::Status::Degraded => crate::watchkeep::DriverState::Degraded,
        crate::model::Status::Starting => crate::watchkeep::DriverState::Starting,
        crate::model::Status::Stub => crate::watchkeep::DriverState::Stub,
        crate::model::Status::Unavailable => crate::watchkeep::DriverState::Degraded,
    };
    serde_json::to_string(&crate::watchkeep::status(&root, driver, now()))
        .map_err(|err| err.to_string())
}

fn watch_revoke(home: &Home, target: Option<&str>) -> Result<String, String> {
    let watch_id = target.unwrap_or("import");
    crate::watchkeep::revoke(&home.mind_dir().join("watches"), watch_id)?;
    watch_status(home)
}

fn job_submit(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    let message_id = target.ok_or_else(|| "operation id is required".to_string())?;
    let payload = text.unwrap_or("report");
    let key = crate::resume::key(&actor(), "local", message_id);
    let job = crate::resume::submit(&home.mind_dir().join("resume"), &key, payload, "none")?;
    serde_json::to_string(&job).map_err(|err| err.to_string())
}

fn capacity_survive_home(home: Option<&Home>, text: Option<&str>) -> Result<String, String> {
    let spec: Value = serde_json::from_str(text.unwrap_or("{}")).map_err(|err| err.to_string())?;
    let live = home.map(crate::capacity::current);
    let ram = spec
        .get("ram_kb")
        .and_then(|v| v.as_u64())
        .or_else(|| live.as_ref().map(|item| item.ram_kb))
        .unwrap_or(8 * 1024 * 1024);
    let disk = spec
        .get("disk_free")
        .and_then(|v| v.as_u64())
        .or_else(|| live.as_ref().map(|item| item.disk_free_bytes))
        .unwrap_or(2 * 1024 * 1024 * 1024);
    let model = spec
        .get("model")
        .and_then(|v| v.as_bool())
        .unwrap_or_else(|| home.map(crate::model::usable).unwrap_or(true));
    serde_json::to_string(&crate::survive::simulate(ram, disk, model))
        .map_err(|err| err.to_string())
}

fn job_classify(home: &Home, target: Option<&str>) -> Result<String, String> {
    let mut runs = Vec::new();
    if let Some(run_id) = target {
        let samples = crate::journal::samples_for_run(home, run_id, "owner")
            .map_err(|err| err.to_string())?;
        let run = samples.first().map(|item| item.run).unwrap_or(1);
        let covered = !samples.iter().any(|item| item.kind == Kind::Gap);
        runs.push((run, samples, covered));
    } else if let Ok(ids) = list_runs(home) {
        for (index, run_id) in ids.into_iter().enumerate() {
            if let Ok(samples) = crate::journal::samples_for_run(home, &run_id, "owner") {
                if samples.is_empty() {
                    continue;
                }
                let covered = !samples.iter().any(|item| item.kind == Kind::Gap);
                let run = samples
                    .first()
                    .map(|item| item.run)
                    .unwrap_or((index as u64) + 1);
                runs.push((run, samples, covered));
            }
        }
    }
    if runs.is_empty() {
        return Err("no local runs are available".into());
    }
    Ok(json!({
        "simulated": true,
        "classifications": crate::yesterday::classify(&runs)
    })
    .to_string())
}

fn job_compat(home: &Home, text: Option<&str>) -> Result<String, String> {
    let spec: Value = serde_json::from_str(text.unwrap_or("{}")).map_err(|err| err.to_string())?;
    let has_media = spec
        .get("has_media")
        .and_then(|v| v.as_bool())
        .unwrap_or_else(|| crate::media::stub_dir(home).is_dir());
    let example_ok = spec
        .get("example_ok")
        .and_then(|v| v.as_bool())
        .unwrap_or_else(|| rehearse_example(home));
    let refusal_ok = spec
        .get("refusal_ok")
        .and_then(|v| v.as_bool())
        .unwrap_or_else(|| refuse_install(home));
    let version = spec.get("version").and_then(|v| v.as_str()).unwrap_or("1");
    serde_json::to_string(&crate::packjob::assess(
        version, has_media, example_ok, refusal_ok,
    ))
    .map_err(|err| err.to_string())
}

fn rehearse_example(home: &Home) -> bool {
    let dir = home.mind_dir().join("compat-rehearsal");
    if fs::create_dir_all(&dir).is_err() {
        return false;
    }
    let path = dir.join("example.txt");
    fs::write(&path, b"ok").is_ok() && fs::read_to_string(path).ok().as_deref() == Some("ok")
}

fn refuse_install(home: &Home) -> bool {
    !home.root.join("pkg.effects").exists()
}

pub fn protocol_execute(
    runtime: &crate::runtime::Runtime,
    origin: crate::context::Origin,
    action: &str,
    target: Option<&str>,
    text: Option<&str>,
) -> Result<String, String> {
    let actor = match crate::caller::current_caller() {
        Some(id) => crate::context::Actor::Named(id),
        None => crate::context::Actor::Operator,
    };
    runtime
        .for_request(crate::context::RequestContext::new(origin, actor))
        .execute(action, target, text)
        .map_err(|err| err.to_string())
}

fn upgrade_rank(home: &Home, text: Option<&str>) -> Result<String, String> {
    let spec: Value = serde_json::from_str(text.unwrap_or("{}")).map_err(|err| err.to_string())?;
    let candidate = spec
        .get("candidate")
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(|s| s.to_string()))
                .collect::<Vec<_>>()
        })
        .unwrap_or_else(|| vec!["camera".into()]);
    let jobs = load_structured_gaps(home);
    let refs: Vec<&str> = candidate.iter().map(|item| item.as_str()).collect();
    serde_json::to_string(&crate::upgrade::rank(&jobs, &refs)).map_err(|err| err.to_string())
}

fn support_ask(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    let peer = target.unwrap_or("support");
    let spec: Value = serde_json::from_str(text.unwrap_or("{}")).unwrap_or(json!({}));
    let grant = load_support_grant(home, peer);
    let granted = grant
        .as_ref()
        .and_then(|value| value.get("granted").and_then(|v| v.as_bool()))
        .unwrap_or(false);
    let revoked = grant
        .as_ref()
        .and_then(|value| value.get("revoked").and_then(|v| v.as_bool()))
        .unwrap_or(false);
    let expired = grant
        .as_ref()
        .and_then(|value| value.get("expires_at").and_then(|v| v.as_u64()))
        .is_some_and(|expiry| now() > expiry);
    let used = grant
        .as_ref()
        .and_then(|value| value.get("used").and_then(|v| v.as_u64()))
        .unwrap_or(0) as u32;
    let max_uses = grant
        .as_ref()
        .and_then(|value| value.get("max_uses").and_then(|v| v.as_u64()))
        .unwrap_or(1) as u32;
    let (complete, before) = support_evidence(home);
    let _ = spec;
    let answer =
        crate::support::disclose(granted, revoked, expired, complete, used, max_uses, before);
    let dir = home.mind_dir().join("support");
    fs::create_dir_all(&dir).ok();
    let record = json!({
        "peer": peer,
        "granted": granted,
        "answer": answer.as_ref().ok()
    });
    fs::write(dir.join("last.json"), record.to_string()).ok();
    match answer {
        Ok(value) => {
            bump_support_use(home, peer, used + 1);
            serde_json::to_string(&value).map_err(|err| err.to_string())
        }
        Err(_) => Err("denied".into()),
    }
}

fn value_report(home: &Home, text: Option<&str>) -> Result<String, String> {
    let spec: Value = serde_json::from_str(text.unwrap_or("{}")).unwrap_or(json!({}));
    let verified = spec
        .get("verified")
        .and_then(|v| v.as_u64())
        .map(|v| v as u32)
        .unwrap_or_else(|| crate::job::verified_count(home));
    let report = crate::value::measure_jobs(crate::value::Jobs {
        verified,
        baseline_minutes: spec
            .get("baseline")
            .and_then(|v| v.as_u64())
            .map(|v| v as u32),
        review: spec.get("review").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
        recovery: spec.get("recovery").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
        helped: spec.get("helped").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
        coverage_complete: spec
            .get("coverage")
            .and_then(|v| v.as_bool())
            .unwrap_or_else(|| {
                list_runs(home)
                    .map(|runs| !runs.is_empty())
                    .unwrap_or(false)
            }),
        retries_deduped: true,
        raw_attempts: verified,
    });
    serde_json::to_string(&report).map_err(|err| err.to_string())
}

fn fact_choose(text: Option<&str>) -> Result<String, String> {
    let spec: Value = serde_json::from_str(text.unwrap_or("{}")).unwrap_or(json!({}));
    let candidates = spec
        .get("candidates")
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(|s| s.to_string()))
                .collect::<Vec<_>>()
        })
        .filter(|items| !items.is_empty())
        .unwrap_or_else(|| vec!["a".into(), "b".into(), "c".into(), "d".into()]);
    let even = crate::uncertainty::Observation {
        id: "even".into(),
        yes: vec!["a".into(), "b".into()],
        no: vec!["c".into(), "d".into()],
        intrusive: 2,
    };
    let uneven = crate::uncertainty::Observation {
        id: "uneven".into(),
        yes: vec!["a".into()],
        no: vec!["b".into(), "c".into(), "d".into()],
        intrusive: 1,
    };
    let settled = spec
        .get("local_settled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let chosen = crate::uncertainty::choose(&candidates, &[even, uneven], settled);
    let reply = crate::uncertainty::accept_reply_at(
        "t1",
        spec.get("reply_task")
            .and_then(|v| v.as_str())
            .unwrap_or("t1"),
        spec.get("late").and_then(|v| v.as_bool()).unwrap_or(false),
        spec.get("refused")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        spec.get("timed_out")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
    );
    Ok(json!({"chosen": chosen, "reply": reply}).to_string())
}

fn statement_open(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    let statement_id = target.unwrap_or("s1");
    let spec: Value = serde_json::from_str(text.unwrap_or("{}")).unwrap_or(json!({}));
    let batch = spec
        .get("batch")
        .and_then(|v| v.as_str())
        .or(text.filter(|value| !value.trim().starts_with('{')))
        .unwrap_or("batch-a");
    let original = spec
        .get("original")
        .and_then(|v| v.as_str())
        .unwrap_or("missing at close");
    let statement = crate::amend::Statement {
        statement_id: statement_id.into(),
        batch: batch.into(),
        original: original.into(),
        original_status: spec
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("missing")
            .into(),
        original_time: now(),
        subscriber: actor(),
        revisions: Vec::new(),
        cancelled: false,
        expired: false,
    };
    crate::amend::save(&home.mind_dir().join("statements"), &statement)?;
    serde_json::to_string(&statement).map_err(|err| err.to_string())
}

fn statement_apply(
    home: &Home,
    target: Option<&str>,
    text: Option<&str>,
) -> Result<String, String> {
    let statement_id = target.unwrap_or("s1");
    let mut statement = crate::amend::load(&home.mind_dir().join("statements"), statement_id)?;
    let spec: Value = serde_json::from_str(text.unwrap_or("{}")).unwrap_or(json!({}));
    crate::amend::apply(
        &mut statement,
        spec.get("batch")
            .and_then(|v| v.as_str())
            .unwrap_or("batch-a"),
        spec.get("evidence_id")
            .and_then(|v| v.as_str())
            .unwrap_or("e1"),
        spec.get("late").and_then(|v| v.as_bool()).unwrap_or(true),
    );
    crate::amend::save(&home.mind_dir().join("statements"), &statement)?;
    serde_json::to_string(&statement).map_err(|err| err.to_string())
}

fn statement_poll(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    let statement_id = target.unwrap_or("s1");
    let statement = crate::amend::load(&home.mind_dir().join("statements"), statement_id)?;
    let after = text.and_then(|v| v.parse().ok()).unwrap_or(0);
    let amendments = crate::amend::poll(&statement, &actor(), after)?;
    Ok(json!({
        "statement_id": statement.statement_id,
        "original_status": statement.original_status,
        "original_time": statement.original_time,
        "amendments": amendments,
        "cursor": statement.revisions.last().map(|item| item.revision).unwrap_or(0)
    })
    .to_string())
}

fn handover_offer(home: &Home, target: Option<&str>) -> Result<String, String> {
    let recipient = target.ok_or_else(|| "recipient is required".to_string())?;
    let handover_id = format!("h-{}", hex::encode(rand::random::<[u8; 8]>()));
    let mut handover = crate::handover::create_bound(&actor(), recipient, true, &handover_id)?;
    if copy_was_verified(home) {
        handover.verified = vec!["copy".into()];
        handover.blocked_repeats = vec!["copy".into()];
    }
    crate::handover::save(&home.mind_dir().join("handovers"), &handover)?;
    serde_json::to_string(&handover).map_err(|err| err.to_string())
}

fn handover_accept(home: &Home, target: Option<&str>) -> Result<String, String> {
    let handover_id = target.ok_or_else(|| "handover id is required".to_string())?;
    let mut handover = crate::handover::load(&home.mind_dir().join("handovers"), handover_id)?;
    let next = crate::handover::accept(&mut handover, &actor())?;
    crate::handover::save(&home.mind_dir().join("handovers"), &handover)?;
    Ok(json!({
        "next": next,
        "can_repeat_copy": crate::handover::can_repeat_copy(&handover),
        "accepted_by": handover.accepted_by
    })
    .to_string())
}

fn guest_replace(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    if home.guest.is_some() {
        return Err("a guest cannot promote itself".into());
    }
    let Some(examples) = live_examples(home) else {
        return Ok(json!({
            "eligible": false,
            "switched": false,
            "verdict": "unknown",
            "reason": "three labeled live runs are required before a replacement"
        })
        .to_string());
    };
    let report = crate::replace::replay(&examples)?;
    let granted = text != Some("revoke");
    let switched = crate::replace::switch_route(&report, true, granted, false)?;
    let root = home.mind_dir().join("replace");
    if target == Some("rollback") {
        crate::replace::rollback(&root, true)?;
    } else {
        crate::replace::apply_route(&root, switched)?;
    }
    Ok(json!({
        "report": report,
        "switched": switched,
        "model_calls": crate::replace::model_calls(if switched { "rule" } else { "guest" }, true)
    })
    .to_string())
}

fn teach_live(home: &Home) -> Result<crate::absence::Rule, String> {
    if let Ok(runs) = list_runs(home) {
        for run_id in runs {
            if let Ok(samples) = crate::journal::samples_for_run(home, &run_id, "owner") {
                if let Some(seq) = samples
                    .iter()
                    .find(|item| item.kind == Kind::CopyVerified)
                    .map(|item| item.seq)
                {
                    if let Ok(rule) = teach(&samples, seq) {
                        return Ok(rule);
                    }
                }
            }
        }
    }
    Err("no complete live run is available to teach from".into())
}

fn live_examples(home: &Home) -> Option<Vec<crate::replace::Example>> {
    let runs = list_runs(home).ok()?;
    if runs.is_empty() {
        return None;
    }
    let rule = teach_live(home).ok()?;
    let mut examples = Vec::new();
    for run_id in runs {
        let samples = crate::journal::samples_for_run(home, &run_id, "owner").ok()?;
        if samples.is_empty() {
            continue;
        }
        let run = samples.first().map(|item| item.run).unwrap_or(0);
        examples.push(crate::replace::Example {
            expected: crate::replace::verdict_name(evaluate(&rule, run, &samples)),
            samples,
        });
    }
    if examples.len() < 3 {
        return None;
    }
    Some(examples)
}

fn questions_dir(home: &Home) -> PathBuf {
    home.mind_dir().join("questions")
}

fn actor() -> String {
    crate::caller::workspace_actor().unwrap_or_else(|| "owner".into())
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn parse_page(text: Option<&str>) -> (u64, u64) {
    let mut after = 0;
    let mut limit = 20;
    if let Some(raw) = text {
        if let Ok(value) = serde_json::from_str::<Value>(raw) {
            after = value.get("after_seq").and_then(|v| v.as_u64()).unwrap_or(0);
            limit = value.get("limit").and_then(|v| v.as_u64()).unwrap_or(20);
        }
    }
    (after, limit.max(1))
}

fn load_preview(home: &Home, preview_id: &str) -> Result<crate::preview::Preview, String> {
    let raw = fs::read_to_string(
        home.mind_dir()
            .join("previews")
            .join(format!("{preview_id}.json")),
    )
    .map_err(|err| err.to_string())?;
    serde_json::from_str(&raw).map_err(|err| err.to_string())
}

fn load_grant(home: &Home) -> Option<String> {
    fs::read_to_string(home.mind_dir().join("delegation.json"))
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|value| {
            value
                .get("grant")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        })
}

fn list_runs(home: &Home) -> Result<Vec<String>, String> {
    let conn = crate::journal::open(home).map_err(|err| err.to_string())?;
    let mut stmt = conn
        .prepare("SELECT run_id FROM runs")
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|err| err.to_string())?;
    Ok(rows.filter_map(|row| row.ok()).collect())
}

fn collect_change_refs(home: &Home) -> Vec<(u64, String)> {
    let mut out = Vec::new();
    if let Ok(runs) = list_runs(home) {
        for run_id in runs {
            if let Ok(page) = crate::journal::read_run(home, &run_id, 0, 100, "owner") {
                for obs in page.observations {
                    out.push((obs.seq, obs.kind));
                }
            }
        }
    }
    out
}

fn copy_was_verified(home: &Home) -> bool {
    fs::read_to_string(crate::receipt::receipts_path(home))
        .unwrap_or_default()
        .lines()
        .any(|line| {
            line.contains("\"action\":\"file.copy\"")
                && (line.contains("\"status\":\"applied\"")
                    || line.contains("\"status\":\"verified\""))
        })
}

fn load_structured_gaps(home: &Home) -> Vec<crate::upgrade::JobGap> {
    let path = home.mind_dir().join("gaps.structured.json");
    if let Ok(raw) = fs::read_to_string(path) {
        if let Ok(jobs) = serde_json::from_str(&raw) {
            return jobs;
        }
    }
    Vec::new()
}

pub fn remember_structured_gap(home: &Home, job_id: &str, missing: Vec<String>, denied: bool) {
    let mut jobs = load_structured_gaps(home);
    jobs.retain(|item| item.job_id != job_id);
    jobs.push(crate::upgrade::JobGap {
        job_id: job_id.into(),
        missing,
        denied,
        unknown: false,
    });
    let _ = fs::write(
        home.mind_dir().join("gaps.structured.json"),
        serde_json::to_vec_pretty(&jobs).unwrap_or_default(),
    );
}

pub fn a2c_op_id(session_id: &str, tool_call_id: &str, durable_id: Option<&str>) -> String {
    if let Some(durable) = durable_id.map(str::trim).filter(|value| !value.is_empty()) {
        format!("durable:{durable}")
    } else if session_id.trim().is_empty() {
        tool_call_id.to_string()
    } else {
        format!("{}:{tool_call_id}", session_id.trim())
    }
}

pub fn recall_a2c(
    home: &Home,
    caller: &str,
    session_id: &str,
    tool_call_id: &str,
    durable_id: Option<&str>,
    payload: &str,
) -> Option<String> {
    recall_op(
        home,
        caller,
        "a2c",
        &a2c_op_id(session_id, tool_call_id, durable_id),
        payload,
    )
}

pub fn store_a2c(
    home: &Home,
    caller: &str,
    session_id: &str,
    tool_call_id: &str,
    durable_id: Option<&str>,
    payload: &str,
    output: &str,
) {
    store_op(
        home,
        caller,
        "a2c",
        &a2c_op_id(session_id, tool_call_id, durable_id),
        payload,
        output,
    );
}

pub fn recall_op(
    home: &Home,
    caller: &str,
    protocol: &str,
    op_id: &str,
    payload: &str,
) -> Option<String> {
    if op_id.is_empty() {
        return None;
    }
    let key = crate::resume::key(caller, protocol, op_id);
    let path = home
        .mind_dir()
        .join("resume")
        .join(format!("{protocol}.json"));
    let all: serde_json::Map<String, Value> = fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    let row = all.get(&key)?;
    let state = row.get("state").and_then(|v| v.as_str()).unwrap_or("");
    if row.get("payload").and_then(|v| v.as_str()) != Some(payload) {
        return Some(json!({"state":"conflict"}).to_string());
    }
    if state == "working" {
        return Some(json!({"state":"unknown"}).to_string());
    }
    row.get("output")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

pub fn claim_op(
    home: &Home,
    caller: &str,
    protocol: &str,
    op_id: &str,
    payload: &str,
) -> Result<(), String> {
    if op_id.is_empty() {
        return Ok(());
    }
    let _guard = OP_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    if let Some(stored) = recall_op(home, caller, protocol, op_id, payload) {
        return Err(stored);
    }
    let dir = home.mind_dir().join("resume");
    fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
    let claim = dir.join(format!(
        "{}.claim",
        crate::resume::key(caller, protocol, op_id).replace(':', "_")
    ));
    match OpenOptions::new().write(true).create_new(true).open(&claim) {
        Ok(_) => {}
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
            if let Some(stored) = recall_op(home, caller, protocol, op_id, payload) {
                return Err(stored);
            }
            return Err(json!({"state":"unknown"}).to_string());
        }
        Err(err) => return Err(err.to_string()),
    }
    store_state_locked(home, caller, protocol, op_id, payload, "", "working")
}

pub fn store_op(
    home: &Home,
    caller: &str,
    protocol: &str,
    op_id: &str,
    payload: &str,
    output: &str,
) {
    let _ = store_state(home, caller, protocol, op_id, payload, output, "verified");
}

fn store_state(
    home: &Home,
    caller: &str,
    protocol: &str,
    op_id: &str,
    payload: &str,
    output: &str,
    state: &str,
) -> Result<(), String> {
    let _guard = OP_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    store_state_locked(home, caller, protocol, op_id, payload, output, state)
}

fn store_state_locked(
    home: &Home,
    caller: &str,
    protocol: &str,
    op_id: &str,
    payload: &str,
    output: &str,
    state: &str,
) -> Result<(), String> {
    if op_id.is_empty() {
        return Ok(());
    }
    let dir = home.mind_dir().join("resume");
    fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
    let path = dir.join(format!("{protocol}.json"));
    let mut all: serde_json::Map<String, Value> = fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    let key = crate::resume::key(caller, protocol, op_id);
    all.insert(
        key,
        json!({"payload": payload, "output": output, "state": state, "expires_ms": now() + 86_400_000}),
    );
    crate::state::write_atomic_bytes(&path, &serde_json::to_vec_pretty(&all).unwrap_or_default())
        .map_err(|err| err.to_string())
}

fn batch_ask(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    let peer_id = target.ok_or_else(|| "peer id is required".to_string())?;
    let spec: Value = serde_json::from_str(text.unwrap_or("{}")).map_err(|err| err.to_string())?;
    let batch_ref = spec
        .get("batch_ref")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "batch_ref is required".to_string())?;
    if batch_ref.contains('/') || batch_ref.contains(' ') {
        return Err("batch_ref is invalid".into());
    }
    let request_id = spec
        .get("request_id")
        .and_then(|v| v.as_str())
        .unwrap_or("r1");
    let expiry = spec
        .get("expiry")
        .and_then(|v| v.as_u64())
        .unwrap_or(now() + 30);
    let complete = spec
        .get("complete")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let peer = load_fake_peer(home, peer_id);
    let receipt = crate::borrow::query(
        &peer,
        peer_id,
        batch_ref,
        request_id,
        now(),
        expiry,
        complete,
    );
    let local_verified = crate::journal::samples_for_run(home, batch_ref, "owner")
        .ok()
        .is_some_and(|samples| samples.iter().any(|item| item.kind == Kind::CopyVerified));
    let combined = crate::borrow::combine(local_verified, &receipt);
    let blob = serde_json::to_string(&receipt).map_err(|err| err.to_string())?;
    if blob.contains('/') || blob.contains("SECRET") {
        return Err("peer answer leaked private data".into());
    }
    Ok(json!({
        "receipt": receipt,
        "local": combined.0,
        "remote": combined.1,
        "dispute": combined.2,
        "simulation": true,
        "live": false,
        "batch_ref": batch_ref
    })
    .to_string())
}

fn guest_summary(home: &Home, target: Option<&str>) -> Result<String, String> {
    if home.guest.is_some() {
        return Err("a guest cannot inspect another guest".into());
    }
    let guest_id = target.ok_or_else(|| "guest id is required".to_string())?;
    let guests = home.load_guests().map_err(|err| err.to_string())?;
    let guest = guests
        .iter()
        .find(|item| item.name == guest_id)
        .ok_or_else(|| "guest was not found".to_string())?;
    let bundle = crate::gate::load_vault_bundle(home).map_err(|err| err.to_string())?;
    let guest_home = Home::for_guest(&home.root, &guest.name);
    let actions = crate::rights::effective(
        &guest_home,
        &bundle.policy.guest_subset(),
        crate::rights::Actor::Guest,
    )
    .allowed_actions;
    let timed_out =
        (guest.stopped && !guest.alive) || home.agent_dir(&guest.name).join("timeout").exists();
    serde_json::to_string(&crate::guestlimit::summary(&guest.name, actions, timed_out))
        .map_err(|err| err.to_string())
}

fn boot_recovery(home: &Home) -> Result<String, String> {
    match crate::generation::last_recovery(home) {
        Some(recovery) => serde_json::to_string(&recovery).map_err(|err| err.to_string()),
        None => Ok(json!({
            "attempted_generation": "none",
            "active_generation": "none",
            "health": "unknown",
            "rollback_reason": null,
            "data_compatible": true
        })
        .to_string()),
    }
}

fn load_fake_peer(home: &Home, peer_id: &str) -> crate::borrow::FakePeer {
    let path = home
        .mind_dir()
        .join("peers")
        .join(format!("{peer_id}.json"));
    if let Ok(raw) = fs::read_to_string(path) {
        if let Ok(value) = serde_json::from_str::<Value>(&raw) {
            let batches = value
                .get("batches")
                .and_then(|v| v.as_array())
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| {
                            Some((
                                item.get(0)?.as_str()?.to_string(),
                                item.get(1)?.as_str()?.to_string(),
                                item.get(2)?.as_u64()?,
                            ))
                        })
                        .collect()
                })
                .unwrap_or_default();
            return crate::borrow::FakePeer {
                peer_id: value
                    .get("peer_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or(peer_id)
                    .into(),
                online: value
                    .get("online")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                batches,
            };
        }
    }
    crate::borrow::FakePeer {
        peer_id: peer_id.into(),
        online: false,
        batches: Vec::new(),
    }
}

fn support_evidence(home: &Home) -> (bool, bool) {
    let Ok(runs) = list_runs(home) else {
        return (false, false);
    };
    let mut saw_complete = false;
    for run_id in runs {
        let Ok(page) = crate::journal::read_run(home, &run_id, 0, 10_000, "owner") else {
            continue;
        };
        let detach = page
            .observations
            .iter()
            .find(|obs| obs.kind == "Detached")
            .map(|obs| obs.seq);
        let failure = page
            .observations
            .iter()
            .find(|obs| obs.kind == "Gap")
            .map(|obs| obs.seq);
        if let (Some(detach), Some(failure)) = (detach, failure) {
            saw_complete = true;
            if detach < failure {
                return (true, true);
            }
        }
    }
    if saw_complete {
        (true, false)
    } else {
        (false, false)
    }
}

fn load_support_grant(home: &Home, peer: &str) -> Option<Value> {
    fs::read_to_string(home.mind_dir().join("support").join(format!("{peer}.json")))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
}

fn bump_support_use(home: &Home, peer: &str, used: u32) {
    let path = home.mind_dir().join("support").join(format!("{peer}.json"));
    if let Some(mut grant) = load_support_grant(home, peer) {
        grant["used"] = json!(used);
        let _ = fs::write(path, grant.to_string());
    }
}
