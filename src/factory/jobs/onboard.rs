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
    let extended = match value.get("headroom") {
        None => false,
        Some(Value::Bool(true)) => true,
        Some(_) => return Err("verification_unavailable".into()),
    };
    let mut blocked = Vec::new();
    if isolation != "container" || spec["isolation"] != "container" {
        blocked.push("missing_isolation");
    }
    let home = &Isolation::Container.scope(original);
    let headroom = if extended {
        let (view, reasons) = assess(home, bundle, &raw, verification, version, &has);
        blocked.extend(reasons);
        view
    } else {
        Value::Null
    };
    // Decline undersized work before contacting any engine.
    if extended && !blocked.is_empty() {
        return Ok(json!({
            "task": "verification", "ready": false, "blocked": blocked, "missing_actions": [],
            "isolation": if isolation.is_empty() { Value::Null } else { json!(isolation) },
            "request": {"verification": verification, "version": version, "isolation": "container"},
            "next": "factory.onboard", "native_fallback": false, "headroom": headroom,
        }));
    }
    let runtime = status(home, bundle, dir);
    if runtime["status"] != "connected" {
        blocked.push("runtime_unavailable");
    }
    if runtime["jobs_eligible"] != true {
        blocked.push("jobs_unavailable");
    }
    let ready = blocked.is_empty();
    let mut report = json!({
        "task": "verification",
        "ready": ready,
        "blocked": blocked,
        "missing_actions": [],
        "isolation": if isolation.is_empty() { Value::Null } else { json!(isolation) },
        "request": {"verification": verification, "version": version, "isolation": "container"},
        "next": if ready { "factory.submit" } else { "factory.onboard" },
        "native_fallback": false,
    });
    if extended {
        report["headroom"] = headroom;
        report["headroom"]["runtime"]["status"] = json!(if runtime["status"] == "connected" {
            "connected"
        } else {
            "unavailable"
        });
    }
    Ok(report)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PrivateCheck {
    verification: String,
    version: String,
    isolation: String,
    headroom: Option<bool>,
}

/// Strict readiness for the private-check task. Shape errors precede any file access.
fn private_check(original: &Home, bundle: &Bundle, dir: &Path, raw: &str) -> Result<Value, String> {
    let invalid = || "invalid_private_check".to_string();
    if raw.len() > 512 {
        return Err(invalid());
    }
    let fields: serde_json::Map<String, Value> =
        serde_json::from_str(raw).map_err(|_| invalid())?;
    let check: PrivateCheck = serde_json::from_str(raw).map_err(|_| invalid())?;
    if fields.contains_key("headroom") && check.headroom != Some(true) {
        return Err(invalid());
    }
    let reference = json!({"verification":check.verification,"version":check.version,"isolation":check.isolation});
    let request =
        super::verification::parse_request(&reference.to_string()).map_err(|_| invalid())?;
    let origin = caller::current_origin().unwrap_or(Origin::Direct);
    let actor = rights::actor_for(
        original,
        origin == Origin::A2c,
        matches!(origin, Origin::A2A | Origin::Acp),
    );
    let allowed = rights::advertised(original, &bundle.policy, actor, origin);
    if [
        "factory.onboard",
        "factory.submit",
        "factory.status",
        "sandbox.status",
    ]
    .iter()
    .any(|action| !allowed.iter().any(|name| name == action))
    {
        return Err("verification_unavailable".into());
    }
    super::verification::load(original, &request, None)?;
    let isolation = request.isolation();
    if isolation != Isolation::Container {
        let home = &isolation.scope(original);
        let mut blocked = Vec::new();
        if check.headroom.is_some() {
            blocked.push("verification_profile_missing");
        } else if managed::profile(home)
            .and_then(|(_, profile)| managed::strict_route(home, &profile))
            .is_err()
        {
            blocked.push("missing_isolation");
        } else {
            let runtime = status(home, bundle, dir);
            let expected = if isolation == Isolation::Gvisor {
                "gvisor"
            } else {
                "kata"
            };
            if runtime["status"] != "connected" || runtime["backend"] != expected {
                blocked.push("runtime_unavailable");
            } else if runtime["jobs_eligible"] != true {
                blocked.push("jobs_unavailable");
            }
        }
        let ready = blocked.is_empty();
        return Ok(json!({
            "task": "private-check", "ready": ready, "blocked": blocked, "missing_actions": [],
            "isolation": isolation, "request": reference,
            "next": if ready { "factory.submit" } else { "factory.onboard" },
            "native_fallback": false,
        }));
    }
    let mut report = verification_preflight(original, bundle, dir, &Value::Object(fields))?;
    report["task"] = json!("private-check");
    Ok(report)
}

fn status(home: &Home, bundle: &Bundle, dir: &Path) -> Value {
    #[cfg(test)]
    if let Some(view) = tests::status() {
        return view;
    }
    managed::execute(home, bundle, dir, "sandbox.status", None, "").unwrap_or(Value::Null)
}

/// Operator-approved resource floor for one exact verification definition.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    id: String,
    version: String,
    spec_sha256: String,
    engine: Isolation,
    architectures: Vec<String>,
    memory_mib: u64,
    cpus: u64,
    disk_mib: u64,
}

fn profile(home: &Home, id: &str) -> Result<Profile, String> {
    let relative = format!("factory/verification-profiles/{id}.json");
    let path = crate::paths::confined_join(&home.root, Path::new(&relative))?;
    let meta = fs::symlink_metadata(path).map_err(|_| "profile_missing")?;
    if !meta.is_file() {
        return Err("invalid_profile".into());
    }
    #[cfg(unix)]
    if std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o077 != 0 {
        return Err("invalid_profile".into());
    }
    let raw = workflow::device_file(home, &relative, 4096)?;
    let profile: Profile = serde_json::from_slice(&raw).map_err(|_| "invalid_profile")?;
    if profile.architectures.is_empty()
        || profile
            .architectures
            .iter()
            .any(|a| !matches!(a.as_str(), "aarch64" | "x86_64"))
    {
        return Err("invalid_profile".into());
    }
    Ok(profile)
}

fn compare(measured: Option<u64>, required: u64) -> Value {
    let state = match measured {
        None => "unknown",
        Some(n) if n < required => "insufficient",
        Some(_) => "sufficient",
    };
    json!({"measured":measured,"required":required,"state":state})
}

fn assess(
    home: &Home,
    bundle: &Bundle,
    spec: &[u8],
    id: &str,
    version: &str,
    has: &dyn Fn(&str) -> bool,
) -> (Value, Vec<&'static str>) {
    let measured = crate::capacity::headroom(home);
    let mut view = json!({"measured":measured,"runtime":{"engine":"container","status":"unchecked"},
        "allocations":0,"resubmission":"owning_agent","off_device_transfer":false,
        "hardware_qualified":false});
    let mut reasons = Vec::new();
    let Ok(floor) = profile(home, id) else {
        return (view, vec!["verification_profile_missing"]);
    };
    if floor.id != id
        || floor.version != version
        || floor.engine != Isolation::Container
        || floor.spec_sha256 != super::evidence::hash(spec)
    {
        return (view, vec!["verification_profile_changed"]);
    }
    let summary = managed::engine_summary(home);
    #[cfg(test)]
    let summary = tests::summary(summary);
    let engine = summary.unwrap_or(Value::Null);
    if engine["backend"] != "docker" {
        view["runtime"]["status"] = json!("unavailable");
        reasons.push("engine_unavailable");
    } else {
        view["runtime"]["runtime_sha256"] = engine["runtime_sha256"].clone();
        if engine["cli_present"] != true {
            view["runtime"]["status"] = json!("unavailable");
            reasons.push("engine_cli_missing");
        }
    }
    match &measured.arch {
        None => reasons.push("architecture_unknown"),
        Some(arch) if !floor.architectures.contains(arch) => {
            reasons.push("architecture_unsupported")
        }
        Some(_) => (),
    }
    let at_least = |own: u64, key: &str| own.max(engine[key].as_u64().unwrap_or(0));
    for (key, value, needed, low, unknown) in [
        (
            "memory",
            measured.memory_mib,
            at_least(floor.memory_mib, "memory_mib"),
            "memory_insufficient",
            "memory_unknown",
        ),
        (
            "cpu",
            measured.cpus,
            at_least(floor.cpus, "cpus"),
            "cpu_insufficient",
            "cpu_unknown",
        ),
        (
            "disk",
            measured.free_disk_mib,
            at_least(floor.disk_mib, "workspace_mib"),
            "disk_insufficient",
            "disk_unknown",
        ),
    ] {
        let item = compare(value, needed);
        match item["state"].as_str() {
            Some("unknown") => reasons.push(unknown),
            Some("insufficient") => reasons.push(low),
            _ => (),
        }
        view[key] = item;
    }
    let capacity = crate::capacity::current(home);
    let scoped = ["factory.submit", "sandbox.create", "sandbox.remove"]
        .iter()
        .all(|a| bundle.policy.allows(a) && capacity.allows(a).is_ok());
    if !scoped || !has("sandbox.status") || !capacity.active("factory-jobs") {
        reasons.push("capacity_or_policy_limit");
    }
    (view, reasons)
}

/// Read-only capacity for one approved verification and its exact profile.
/// The engine is never contacted.
pub(super) fn continuity(
    original: &Home,
    bundle: &Bundle,
    reference: &Value,
    pinned: &str,
) -> Result<Value, String> {
    let unavailable = || "verification_unavailable".to_string();
    let request =
        super::verification::parse_request(&reference.to_string()).map_err(|_| unavailable())?;
    if request.isolation() != Isolation::Container {
        return Err(unavailable());
    }
    let origin = caller::current_origin().unwrap_or(Origin::Direct);
    let actor = rights::actor_for(
        original,
        origin == Origin::A2c,
        matches!(origin, Origin::A2A | Origin::Acp),
    );
    let allowed = rights::advertised(original, &bundle.policy, actor, origin);
    let has = |action: &str| allowed.iter().any(|name| name == action);
    if !has("factory.onboard") || !has("factory.status") || !has("sandbox.status") {
        return Err(unavailable());
    }
    super::verification::load(original, &request, None)?;
    let id = reference["verification"].as_str().ok_or_else(unavailable)?;
    let version = reference["version"].as_str().ok_or_else(unavailable)?;
    let spec = workflow::device_file(
        original,
        &format!("factory/verification/{id}.json"),
        64 * 1024,
    )
    .map_err(|_| unavailable())?;
    let home = &Isolation::Container.scope(original);
    let (mut headroom, mut blocked) = assess(home, bundle, &spec, id, version, &has);
    let mut floor = Value::Null;
    if let Ok(found) = profile(home, id) {
        let raw = workflow::device_file(
            home,
            &format!("factory/verification-profiles/{id}.json"),
            4096,
        )
        .map_err(|_| unavailable())?;
        let digest = super::evidence::hash(&raw);
        if digest != pinned {
            blocked.retain(|r| *r != "verification_profile_changed");
            blocked.insert(0, "verification_profile_changed");
            headroom = json!({"measured": headroom["measured"], "runtime": {"engine":"container","status":"unchecked"},
                "allocations":0,"resubmission":"owning_agent","off_device_transfer":false,"hardware_qualified":false});
        } else if !blocked.contains(&"verification_profile_changed") {
            floor = json!({"sha256":digest,"id":found.id,"version":found.version,"spec_sha256":found.spec_sha256,
                "engine":found.engine,"architectures":found.architectures,"memory_mib":found.memory_mib,
                "cpus":found.cpus,"disk_mib":found.disk_mib});
        }
    }
    Ok(json!({"request":reference,"profile":floor,"headroom":headroom,"blocked":blocked}))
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
    if target == Some("private-check") {
        return private_check(original, bundle, dir, raw);
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::write_private;
    use std::cell::Cell;

    thread_local! {
        static ENGINE: Cell<bool> = const { Cell::new(false) };
        static PROBES: Cell<usize> = const { Cell::new(0) };
    }

    pub(super) fn status() -> Option<Value> {
        ENGINE.with(Cell::get).then(|| {
            PROBES.with(|p| p.set(p.get() + 1));
            json!({"status":"connected","jobs_eligible":true,"backend":"docker"})
        })
    }

    pub(super) fn summary(found: Result<Value, String>) -> Result<Value, String> {
        found.map(|mut view| {
            if ENGINE.with(Cell::get) {
                view["cli_present"] = json!(true);
            }
            view
        })
    }

    const ARM: &str = "arch aarch64\nram_kb 2097152\navailable_kb 524288\ncpu_count 2\ndisk_free_bytes 536870912\n";
    const X86: &str = "arch x86_64\nram_kb 16777216\navailable_kb 8388608\ncpu_count 8\ndisk_free_bytes 17179869184\n";

    fn copy(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let dest = to.join(entry.file_name());
            if entry.path().is_dir() {
                copy(&entry.path(), &dest);
            } else {
                fs::copy(entry.path(), dest).unwrap();
            }
        }
    }

    struct Device {
        _root: tempfile::TempDir,
        home: Home,
        bundle: Bundle,
    }

    impl Device {
        fn new(sample: &str) -> Self {
            let root = tempfile::tempdir().unwrap();
            let home = Home::new(root.path());
            home.ensure_layout().unwrap();
            copy(
                &Path::new(env!("CARGO_MANIFEST_DIR")).join("trusted"),
                &home.vault_dir(),
            );
            let factory = home.root.join("factory");
            for folder in [
                "verification",
                "verification-profiles",
                "installed/operator",
            ] {
                fs::create_dir_all(factory.join(folder)).unwrap();
            }
            fs::write(
                factory.join("runtime.json"),
                json!({"backend":"docker","image":"builder","repositories":["local:app"]})
                    .to_string(),
            )
            .unwrap();
            fs::write(factory.join("peer.token"), "PEER-SECRET").unwrap();
            fs::write(crate::capacity::stub_path(&home), sample).unwrap();
            let spec = json!({"id":"check","version":"v1","allowed_callers":["operator"],"isolation":"container",
                "cases":[{"input":"PRIVATE"}]}).to_string();
            write_private(&factory.join("verification/check.json"), &spec).unwrap();
            let floor = json!({"id":"check","version":"v1","spec_sha256":super::super::evidence::hash(spec.as_bytes()),
                "engine":"container","architectures":["aarch64","x86_64"],"memory_mib":2048,"cpus":2,"disk_mib":1024});
            write_private(
                &factory.join("verification-profiles/check.json"),
                &floor.to_string(),
            )
            .unwrap();
            let bundle = crate::gate::load_vault_bundle(&home).unwrap();
            ENGINE.with(|e| e.set(true));
            PROBES.with(|p| p.set(0));
            Device {
                _root: root,
                home,
                bundle,
            }
        }

        fn dir(&self) -> std::path::PathBuf {
            self.home.root.join("factory/installed/operator")
        }

        fn ask(&self, body: Value) -> Result<Value, String> {
            super::super::execute(
                &self.home,
                &self.bundle,
                &self.dir(),
                "factory.onboard",
                Some("build"),
                &body.to_string(),
            )
        }

        fn preflight(&self) -> Value {
            let view = self.ask(json!({"verification":"check","version":"v1","isolation":"container","headroom":true})).unwrap();
            let text = view.to_string();
            assert!(!text.contains("PEER-SECRET") && !text.contains("PRIVATE"));
            assert_eq!(fs::read_dir(self.dir()).unwrap().count(), 0);
            assert_eq!(view["native_fallback"], false);
            assert_eq!(view["headroom"]["allocations"], 0);
            assert_eq!(view["headroom"]["off_device_transfer"], false);
            assert_eq!(view["headroom"]["hardware_qualified"], false);
            assert_eq!(view["headroom"]["resubmission"], "owning_agent");
            view
        }
    }

    #[test]
    fn uos_c03_small_arm_declines_and_x86_reference_passes_preflight() {
        let small = Device::new(ARM);
        let view = small.preflight();
        assert_eq!(view["ready"], false);
        assert_eq!(
            view["blocked"],
            json!(["memory_insufficient", "disk_insufficient"])
        );
        assert_eq!(
            view["headroom"]["memory"],
            json!({"measured":512,"required":2048,"state":"insufficient"})
        );
        assert_eq!(view["headroom"]["runtime"]["status"], "unchecked");
        assert_eq!(view["next"], "factory.onboard");
        assert_eq!(PROBES.with(Cell::get), 0);

        let large = Device::new(X86);
        let view = large.preflight();
        assert_eq!(view["ready"], true, "{view}");
        assert_eq!(view["headroom"]["measured"]["arch"], "x86_64");
        assert_eq!(view["headroom"]["measured"]["simulated"], true);
        assert_eq!(view["headroom"]["runtime"]["status"], "connected");
        assert_eq!(view["next"], "factory.submit");
        let plain = large
            .ask(json!({"verification":"check","version":"v1","isolation":"container"}))
            .unwrap();
        assert!(plain.get("headroom").is_none());
    }

    #[test]
    fn uos_c03_missing_measurements_engine_and_authority_stay_blocked() {
        let device = Device::new("");
        let view = device.preflight();
        assert_eq!(view["ready"], false);
        for key in ["memory", "cpu", "disk"] {
            assert!(view["headroom"][key]["measured"].is_null());
            assert_eq!(view["headroom"][key]["state"], "unknown");
        }
        assert!(view["headroom"]["measured"]["arch"].is_null());

        fs::write(crate::capacity::stub_path(&device.home), X86).unwrap();
        let other = device.ask(json!({"verification":"check","version":"v1","isolation":"microvm","headroom":true})).unwrap();
        assert_eq!(other["blocked"], json!(["missing_isolation"]));
        assert_eq!(PROBES.with(Cell::get), 0);

        let hidden = caller::with_caller(Some("stranger".into()), || {
            device.ask(json!({"verification":"check","version":"v1","isolation":"container","headroom":true}))
        });
        assert_eq!(hidden.unwrap_err(), "verification_unavailable");

        let runtime = device.home.root.join("factory/runtime.json");
        fs::write(
            &runtime,
            json!({"gateway":"https://peer.example","image":"verifier"}).to_string(),
        )
        .unwrap();
        let view = device.preflight();
        assert_eq!(view["headroom"]["runtime"]["status"], "unavailable");
        assert!(view["blocked"]
            .as_array()
            .unwrap()
            .contains(&json!("engine_unavailable")));
        assert!(!view.to_string().contains("peer.example"));

        let floor = device
            .home
            .root
            .join("factory/verification-profiles/check.json");
        let mut changed: Value = serde_json::from_slice(&fs::read(&floor).unwrap()).unwrap();
        changed["spec_sha256"] = json!("0".repeat(64));
        write_private(&floor, &changed.to_string()).unwrap();
        assert_eq!(
            device.preflight()["blocked"],
            json!(["verification_profile_changed"])
        );
        fs::remove_file(floor).unwrap();
        assert_eq!(
            device.preflight()["blocked"],
            json!(["verification_profile_missing"])
        );
    }
}
