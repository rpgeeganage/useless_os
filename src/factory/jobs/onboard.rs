//! Read-only checks for a specific task under the requesting caller's rights.
use super::{managed, workflow, Goal};
use crate::{
    bundle::Bundle, caller, context::Origin, factory::Isolation, provider, rights, state::Home,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{fs, path::Path};

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Options {
    #[serde(default)]
    isolation: Isolation,
    program: Option<String>,
    pipeline: Option<String>,
    event: Option<String>,
    language: Option<String>,
    #[serde(default)]
    test_only: bool,
    #[serde(default)]
    session: bool,
    candidates: Option<Vec<Isolation>>,
    #[serde(default)]
    min_ram_mib: u64,
    #[serde(default)]
    min_free_mib: u64,
}

fn actor_name() -> String {
    caller::current_caller().unwrap_or_else(|| "operator".into())
}

fn verification_preflight(
    original: &Home,
    bundle: &Bundle,
    dir: &Path,
    value: &Value,
) -> Result<Value, String> {
    let verification = value
        .get("verification")
        .and_then(Value::as_str)
        .ok_or("verification_unavailable")?;
    let version = value
        .get("version")
        .and_then(Value::as_str)
        .ok_or("verification_unavailable")?;
    let isolation = value.get("isolation").and_then(Value::as_str).unwrap_or("");
    if verification.is_empty()
        || version.is_empty()
        || verification.len() > 48
        || version.len() > 48
        || !verification
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        || !version
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err("verification_unavailable".into());
    }
    let caller = actor_name();
    if caller != "operator" && caller::current_caller().is_none() {
        return Err("verification_unavailable".into());
    }
    let origin = caller::current_origin().unwrap_or(Origin::Direct);
    let actor = rights::actor_for(
        original,
        origin == Origin::A2c,
        matches!(origin, Origin::A2A | Origin::Acp),
    );
    let allowed = rights::advertised(original, &bundle.policy, actor, origin);
    let has = |action: &str| allowed.iter().any(|name| name == action);
    if !has("factory.submit") || !has("factory.status") || !has("factory.onboard") {
        return Err("verification_unavailable".into());
    }
    let relative = format!("factory/verification/{verification}.json");
    let path = crate::paths::confined_join(&original.root, Path::new(&relative))
        .map_err(|_| "verification_unavailable".to_string())?;
    let meta = fs::symlink_metadata(&path).map_err(|_| "verification_unavailable".to_string())?;
    if !meta.file_type().is_file() {
        return Err("verification_unavailable".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o077 != 0 {
            return Err("verification_unavailable".into());
        }
    }
    let raw = fs::read(&path).map_err(|_| "verification_unavailable".to_string())?;
    let spec: Value =
        serde_json::from_slice(&raw).map_err(|_| "verification_unavailable".to_string())?;
    let permitted = spec["allowed_callers"].as_array().is_some_and(|items| {
        items
            .iter()
            .any(|item| item.as_str() == Some(caller.as_str()))
    });
    if spec["id"] != verification || spec["version"] != version || !permitted {
        return Err("verification_unavailable".into());
    }
    let mut blocked = Vec::new();
    if isolation != "container" || spec["isolation"] != "container" {
        blocked.push("missing_isolation");
    }
    let home = &Isolation::Container.scope(original);
    let runtime =
        managed::execute(home, bundle, dir, "sandbox.status", None, "").unwrap_or(Value::Null);
    if runtime["status"] != "connected" {
        blocked.push("runtime_unavailable");
    }
    if runtime["jobs_eligible"] != true {
        blocked.push("jobs_unavailable");
    }
    let ready = blocked.is_empty();
    Ok(json!({
        "task": "verification",
        "ready": ready,
        "blocked": blocked,
        "missing_actions": [],
        "isolation": if isolation.is_empty() { Value::Null } else { json!(isolation) },
        "request": {"verification": verification, "version": version, "isolation": "container"},
        "next": if ready { "factory.submit" } else { "factory.onboard" },
        "native_fallback": false,
    }))
}

fn inference_ready(home: &Home, bundle: &Bundle) -> bool {
    match provider::active_mode(home, bundle).as_str() {
        "local" => true,
        "remote" => provider::remote_ready(home, bundle).is_ok(),
        _ => false,
    }
}

pub(super) fn inspect(
    original: &Home,
    bundle: &Bundle,
    dir: &Path,
    target: Option<&str>,
    raw: &str,
) -> Result<Value, String> {
    if !raw.is_empty() {
        if let Ok(value) = serde_json::from_str::<Value>(raw) {
            if value.get("verification").is_some() {
                return verification_preflight(original, bundle, dir, &value);
            }
        }
    }
    let name = target.unwrap_or("first-run");
    let tasks: Value = serde_json::from_str(include_str!("../tasks.json")).map_err(super::error)?;
    let task = tasks.get(name).ok_or("unknown_factory_task")?;
    let mut opts: Options = if raw.is_empty() {
        Options::default()
    } else {
        serde_json::from_str(raw).map_err(|_| "invalid_onboarding_options")?
    };
    if let Some(choices) = opts.candidates.take() {
        // Selection is advisory and read-only. A pinned request cannot also
        // request alternatives. Never derive a fallback from the default.
        if choices.is_empty()
            || choices.len() > 4
            || choices
                .iter()
                .enumerate()
                .any(|(i, c)| *c == Isolation::Managed || choices[..i].contains(c))
            || serde_json::from_str::<Value>(raw)
                .map_err(super::error)?
                .get("isolation")
                .is_some()
            || !matches!(
                task["onboard_scope"].as_str(),
                Some("runtime" | "pipeline" | "incident")
            )
        {
            return Err("invalid_isolation_candidates".into());
        }
        let mut checked = Vec::new();
        let mut result = None;
        for choice in choices {
            opts.isolation = choice;
            let report = check(original, bundle, dir, name, task, &opts)?;
            checked.push(
                json!({"isolation":choice,"ready":report["ready"],"blocked":report["blocked"]}),
            );
            let ready = report["ready"] == true;
            result = Some(report);
            if ready {
                break;
            }
        }
        let mut report = result.ok_or("invalid_isolation_candidates")?;
        report["checked"] = json!(checked);
        if report["ready"] != true {
            report["next"] = json!("No eligible candidate. Stop without submitting.");
        }
        return Ok(report);
    }
    check(original, bundle, dir, name, task, &opts)
}

fn check(
    original: &Home,
    bundle: &Bundle,
    dir: &Path,
    name: &str,
    task: &Value,
    opts: &Options,
) -> Result<Value, String> {
    // The website and offline clients read the same option groups. This is
    // the device's compiled catalog, never a scope supplied by the caller.
    let scope = task["onboard_scope"]
        .as_str()
        .ok_or("invalid_factory_tasks")?;
    let (program_task, project, execution) = match scope {
        "program" => (true, false, true),
        "pipeline" | "incident" => (false, true, true),
        "runtime" => (false, false, true),
        "caller" => (false, false, false),
        _ => return Err("invalid_factory_tasks".into()),
    };
    if opts.language.as_ref().is_some_and(|s| {
        name != "sandbox" || !matches!(s.as_str(), "node" | "go" | "rust" | "python")
    }) {
        return Err("invalid_inline_language".into());
    }
    if (opts.session && name != "sandbox")
        || ((program_task || !execution) && (opts.min_ram_mib > 0 || opts.min_free_mib > 0))
    {
        return Err("inapplicable_onboarding_options".into());
    }
    if opts.test_only && name != "build" {
        return Err("inapplicable_onboarding_options".into());
    }
    if !program_task && opts.program.is_some() {
        return Err("inapplicable_onboarding_options".into());
    }
    if (!project && opts.pipeline.is_some())
        || (scope != "incident" && opts.event.is_some())
        || (!execution && opts.isolation != Isolation::Managed)
    {
        return Err("inapplicable_onboarding_options".into());
    }
    let home = &opts.isolation.scope(original);
    let origin = caller::current_origin().unwrap_or(Origin::Direct);
    let actor = rights::actor_for(
        home,
        origin == Origin::A2c,
        matches!(origin, Origin::A2A | Origin::Acp),
    );
    // Discovery and the outer call gate use the device profile. A routed
    // job must satisfy both that gate and the chosen runtime's limits.
    let mut allowed = rights::advertised(original, &bundle.policy, actor, origin);
    if opts.isolation != Isolation::Managed {
        let capacity = crate::capacity::current(home);
        allowed.retain(|action| capacity.allows(action).is_ok());
    }
    let has = |a: &str| allowed.iter().any(|s| s == a);
    let mut missing = Vec::new();
    for action in task["actions"].as_array().ok_or("invalid_factory_tasks")? {
        let key = action.as_str().ok_or("invalid_factory_tasks")?;
        if !has(key) {
            missing.push(key);
        }
    }
    let mut blocked = vec![];
    if !missing.is_empty() {
        blocked.push("missing_actions");
    }
    if program_task && missing.is_empty() {
        let mut check = if let Some(program) = &opts.program {
            super::controller::negotiate(original, bundle, dir, program)?
        } else {
            json!({"ready":false,"blocked":["select_program"],"isolation":opts.isolation})
        };
        if check["isolation"] != json!(opts.isolation) {
            return Err("isolation_mismatch".into());
        }
        if matches!(name, "rollout" | "service") && opts.program.is_some() {
            check["ready"] = check["rollout_ready"].clone();
            check["blocked"] = check["rollout_blocked"].clone();
        }
        if name == "storage" && opts.program.is_some() {
            check["ready"] = json!(check["service_control_ready"] == true);
            check["blocked"] = if check["ready"] == true {
                json!([])
            } else {
                json!(["service_database_unavailable"])
            };
        }
        if matches!(name, "transfer" | "application") && opts.program.is_some() {
            check["provisioning_required"] = json!(true);
        }
        if name == "backup" && opts.program.is_some() {
            let available = check["service_control_ready"] == true
                && check["service"]["backup_slots"].as_u64().unwrap_or(0) > 0;
            check["ready"] = json!(available);
            check["blocked"] = if available {
                json!([])
            } else {
                json!(["backup_unavailable"])
            };
        }
        if name == "maintenance"
            && opts.program.is_some()
            && check["maintenance"].as_array().is_none_or(|v| v.is_empty())
        {
            check["ready"] = json!(false);
            if let Some(list) = check["blocked"].as_array_mut() {
                list.push(json!("maintenance_disabled"));
            }
        }
        if name == "service" && opts.program.is_some() && check["service"].is_null() {
            check["ready"] = json!(false);
            if let Some(list) = check["blocked"].as_array_mut() {
                list.push(json!("service_disabled"));
            }
        }
        if matches!(name, "rollout" | "service") && check["delivery"] == false {
            check["ready"] = json!(false);
            if let Some(list) = check["blocked"].as_array_mut() {
                list.push(json!("delivery_unavailable"));
            }
        }
        check["task"] = json!(name);
        check["missing_actions"] = json!([]);
        check["actions"] = task["actions"].clone();
        check["next"] = if check["ready"] == true {
            task["instruction"].clone()
        } else {
            json!("Check the approved program with factory.negotiate.")
        };
        return Ok(check);
    }
    let mut runtime = Value::Null;
    let mut pipeline = Value::Null;
    let mut candidates = vec![];
    if execution && has("sandbox.status") {
        runtime = managed::execute(home, bundle, dir, "sandbox.status", None, "")?;
        if let Some(reason) = runtime["status"].as_str().filter(|r| *r != "connected") {
            blocked.push(reason);
        }
        if runtime["jobs_eligible"] != true {
            blocked.push("jobs_unavailable");
        }
        if opts.session && runtime["sessions"] != true {
            blocked.push("sessions_disabled")
        }
        let available = crate::capacity::current(home);
        if available.ram_kb / 1024 < opts.min_ram_mib
            || available.disk_free_bytes / 1024 / 1024 < opts.min_free_mib
        {
            blocked.push("insufficient_capacity");
        }
        if runtime["status"] == "connected" {
            if let Some(lang) = opts.language.as_deref().filter(|s| *s != "python") {
                if !runtime["inline_languages"]
                    .as_array()
                    .is_some_and(|arr| arr.iter().any(|v| v == lang))
                {
                    blocked.push("inline_language_disabled");
                }
            } else if matches!(
                name,
                "first-run" | "sandbox" | "delivery" | "isolation" | "solve"
            ) && runtime["inline_python"] != true
            {
                blocked.push("inline_python_disabled");
            }
            if matches!(name, "build" | "prepare" | "templates")
                && runtime["repositories_configured"] != true
            {
                blocked.push("approved_source_required");
            }
            if name == "solve" {
                if runtime["generate_python"] != true {
                    blocked.push("generation_disabled");
                } else if runtime["inline_python"] == true && Goal::ready(home, bundle).is_err() {
                    blocked.push("inference_unavailable");
                }
            }
        }
        if name != "runtime" {
            let mut internal = vec!["sandbox.create", "sandbox.remove"];
            if project {
                internal.push("factory.execute");
            }
            if matches!(name, "prepare" | "templates") {
                internal.push("factory.build");
            }
            if project || name == "build" {
                internal.extend(["factory.build", "factory.test"]);
                if !opts.test_only {
                    internal.push("factory.run");
                }
            }
            if name == "build" && !opts.test_only {
                internal.extend(["factory.install", "factory.remove"]);
            }
            if name == "solve" {
                internal.extend(["sandbox.run", "mind.ask"]);
            }
            if internal
                .iter()
                .any(|t| !bundle.policy.allows(t) || crate::capacity::allows(home, t).is_err())
            {
                blocked.push("device_job_policy");
            }
        }
    }
    if name == "roles" && !inference_ready(home, bundle) {
        blocked.push("inference_unavailable");
    }
    if project && has("factory.discover") {
        let catalog = workflow::discover(home, bundle)?;
        let entries = catalog["pipelines"]
            .as_object()
            .ok_or("invalid_pipeline_catalog")?;
        candidates.extend(entries.keys().cloned());
        if let Some(key) = &opts.pipeline {
            if let Some(entry) = entries.get(key) {
                pipeline = entry.clone();
                if entry["requirements"].is_string() {
                    blocked.push("pipeline_unavailable");
                }
                if name == "quality"
                    && (entry["build"] != "python" || !entry["min_coverage_percent"].is_number())
                {
                    blocked.push("python_coverage_required");
                }
                let generate = matches!(name, "model" | "github" | "incidents");
                if generate && entry["builder"] != true {
                    blocked.push("agent_builder_required");
                }
                if (entry["resident_checks"] == true
                    || (generate && entry["resident_builder"] == true))
                    && !inference_ready(home, bundle)
                {
                    blocked.push("inference_unavailable");
                }
                if name == "github"
                    && entry["github"]
                        .as_str()
                        .is_none_or(|s| s.eq_ignore_ascii_case("owner/repo"))
                {
                    blocked.push("github_source_required");
                }
                if name == "incidents" {
                    if entry["planner"] != true {
                        blocked.push("planner_required");
                    }
                    let event = opts.event.as_deref().unwrap_or("alert");
                    if !entry["events"]
                        .as_array()
                        .is_some_and(|items| items.iter().any(|e| e == event))
                    {
                        blocked.push("event_not_enabled");
                    }
                }
            } else {
                blocked.push("unknown_pipeline");
            }
        } else {
            blocked.push(if entries.is_empty() {
                "no_approved_pipeline"
            } else {
                "select_pipeline"
            });
        }
    }
    let ready = blocked.is_empty();
    let next = if ready {
        task["instruction"].as_str().unwrap_or_default()
    } else if blocked.contains(&"runtime_not_configured") {
        "An authorized maintainer must prepare a runtime. Check again under this identity."
    } else if blocked.contains(&"select_pipeline") {
        "Supply the intended approved pipeline and check again."
    } else {
        "Resolve the listed prerequisites before submitting. Keep the same isolation and caller."
    };
    let mut result = json!({"task":name,"ready":ready,"blocked":blocked,"missing_actions":missing,
        "isolation":opts.isolation,"backend":runtime["backend"],"status":runtime["status"],"build":runtime["build"],
        "pipeline":pipeline,"pipelines":candidates,"client":task["client"],"device":task["device"],
        "inputs":task["inputs"],"actions":task["actions"],"next":next,"native_fallback":false});
    if execution && has("sandbox.status") {
        let c = crate::capacity::current(home);
        result["sessions"] = runtime["sessions"].clone();
        result["inline_languages"] = runtime["inline_languages"].clone();
        result["tier"] = json!(c.tier);
        result["resources"] = json!({"cpu":c.cpu_count,"ram_mib":c.ram_kb/1024,"free_mib":c.disk_free_bytes/(1024*1024)});
        result["parallel_jobs"] = runtime["parallel_jobs"].clone();
        result["queue_capacity"] = runtime["queue_capacity"].clone();
    }
    if name == "runtime" && has("sandbox.status") {
        for key in [
            "jobs_eligible",
            "inline_python",
            "generate_python",
            "model_mode",
            "parallel_jobs",
            "queue_capacity",
        ] {
            result[key] = runtime[key].clone();
        }
    }
    if ready && name == "first-run" {
        result["example"] =
            json!({"python":"print(6 * 7)","expect":"42","isolation":opts.isolation});
    }
    Ok(result)
}
