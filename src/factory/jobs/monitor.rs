//! Operator-only device view. Project known lifecycle fields, never the
//! worker's payload, logs, source, environment identity or raw error strings.
use super::{error, managed, now, Job};
use crate::{auth, bundle::Bundle, caller, paths, state::Home};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs, io::Read, path::Path};
use url::Url;

const LIMIT: usize = 64;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Interface {
    label: String,
    url: String,
}

fn interfaces(home: &Home) -> Result<Vec<Value>, String> {
    let path = Path::new("factory/interfaces.json");
    if !paths::confined_join(&home.root, path)?
        .try_exists()
        .map_err(error)?
    {
        return Ok(vec![]);
    }
    let mut raw = Vec::new();
    paths::open_read(&home.root, path)?
        .take(16385)
        .read_to_end(&mut raw)
        .map_err(error)?;
    if raw.len() > 16384 {
        return Err("invalid_interfaces".into());
    }
    let items: Vec<Interface> = serde_json::from_slice(&raw).map_err(error)?;
    if items.len() > 8 {
        return Err("too_many_interfaces".into());
    }
    items.into_iter().map(dashboard_link).collect()
}

fn dashboard_link(item: Interface) -> Result<Value, String> {
    let url = Url::parse(&item.url).map_err(error)?;
    let local = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    let transport = url.scheme() == "https" || url.scheme() == "http" && local;
    if !transport
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || item.label.trim().is_empty()
        || item.label.chars().count() > 48
        || item.label.chars().any(char::is_control)
    {
        return Err("invalid_interface".into());
    }
    Ok(json!({
        "label": item.label,
        "url": url.as_str(),
        "origin": url.origin().ascii_serialization(),
    }))
}

fn stage_summary(step: &Value) -> Value {
    json!({
        "action": step["action"],
        "status": step["status"],
        "at_ms": step["at_ms"],
        "duration_ms": step["duration_ms"],
        "attempt": step["attempt"],
    })
}

pub(super) fn reason(report: &Value) -> Option<&str> {
    match report["error"].as_str()? {
        s @ ("queue_timeout"
        | "caller_revoked"
        | "policy_changed"
        | "isolation_unavailable"
        | "isolation_backend_mismatch"
        | "invalid_runtime_config"
        | "runtime_not_configured"
        | "backend_mismatch"
        | "runtime_changed"
        | "workflow_changed"
        | "feature_disabled"
        | "agent_budget_exhausted"
        | "time_budget_exhausted"
        | "holdout_failed"
        | "integration_failed"
        | "mutation_survived"
        | "performance_regression"
        | "worker_digest_mismatch"
        | "cache_digest_mismatch"
        | "snapshot_changed"
        | "snapshot_wrong_program"
        | "empty_change"
        | "storage_budget_exhausted"
        | "baseline_changed"
        | "policy_or_runtime_changed"
        | "preparation_blocked"
        | "toolchain_or_dependency_check_failed"
        | "coverage_too_low"
        | "review_failed"
        | "regression_not_reproduced"
        | "verification_failed"
        | "approval_required"
        | "generation_disabled"
        | "generation_failed"
        | "inference_unavailable"
        | "output_mismatch"
        | "gateway_unavailable"
        | "docker_unavailable"
        | "kata_runtime_unavailable"
        | "endpoint_failed"
        | "dependency_pin_mismatch"
        | "agent_calls_disabled"
        | "workspace_preparation_failed"
        | "worker_execution_failed"
        | "sandbox_provisioning_failed"
        | "provisioning_failed"
        | "sandbox_policy_changed"
        | "sandbox_identity_changed"
        | "sandbox_limit_reached"
        | "local_image_required"
        | "image_lookup_failed"
        | "image_volumes_denied"
        | "worker_output_too_large"
        | "inline_python_disabled") => Some(s),
        "command timed out" | "command output timed out" => Some("command_timeout"),
        _ => Some("stage_failed"),
    }
}

fn permission(home: &Home, bundle: &Bundle, tool: &str) -> bool {
    bundle.policy.allows(tool) && crate::capacity::allows(home, tool).is_ok()
}

fn operation_view(record: &Value, history: &Value, caller: &str) -> Value {
    let program = record["program"].as_str().unwrap_or_default();
    let release = &history["releases"][program];
    let mut stages = Vec::new();
    if let Some(steps) = record["timeline"].as_object() {
        for (name, step) in steps {
            stages.push(json!({"stage":name, "status":step["status"],
                "duration_ms":step["duration_ms"], "started_ms":step["started_ms"], "job":step["job"]}));
        }
    }
    stages.sort_by_key(|step| step["started_ms"].as_u64());
    // Never include the request, reason, changes, or service response in this projection.
    json!({"caller":caller, "program":record["program"], "name":record["name"],
        "status":record["status"], "action":record["action"], "stage":record["stage"],
        "next_action":record["next_action"], "next_ms":record["next_ms"],
        "submitted_ms":record["submitted_ms"], "finished_ms":record["finished_ms"], "stages":stages,
        "health":release["health"], "percent":release["percent"], "decision":release["traffic"]["decision"],
        "lifecycle":history["lifecycle"][program]["state"], "probe_blocked":release["blocked"]==true,
        "next_probe_ms":release["next_ms"]})
}

pub(in crate::factory) fn execute(
    home: &Home,
    bundle: &Bundle,
    action: &str,
    target: Option<&str>,
    text: &str,
) -> Result<Value, String> {
    let change = action == "factory.intervene";
    let controls = ["factory.monitor", "factory.cancel", "factory.intervene"]
        .iter()
        .all(|t| permission(home, bundle, t));
    if change
        && (!controls
            || target.is_none()
            || !(matches!(text, "cancel" | "cleanup") || text.starts_with('{')))
    {
        return Err("explicit_operator_action_required".into());
    }
    let root = paths::confined_join(&home.root, Path::new("factory/installed"))?;
    let accounts = if auth::enabled(home) {
        auth::enrollment_labels(home)?
    } else {
        Default::default()
    };
    let owner = |scope: &str| {
        if scope == "operator" {
            "Operator"
        } else {
            accounts
                .get(scope.trim_start_matches("caller-"))
                .map(String::as_str)
                .unwrap_or("Former caller")
        }
    };
    let mut environments = vec![];
    let mut programs = vec![];
    let mut job_ids = std::collections::BTreeMap::new();
    let mut overview = vec![];
    let mut releases = vec![];
    let mut recent = std::collections::BinaryHeap::new();
    let mut unreadable = 0;
    let mut total = 0;
    if root.try_exists().map_err(error)? {
        for dir in fs::read_dir(&root).map_err(error)? {
            let scope = dir
                .map_err(error)?
                .file_name()
                .into_string()
                .map_err(|_| "invalid_scope")?;
            if scope != "operator" && !scope.strip_prefix("caller-").is_some_and(caller::safe_id) {
                continue;
            }
            let base = paths::confined_join(&root, Path::new(&scope))?;
            if !change && managed::inventory(&base, owner(&scope), &mut environments).is_err() {
                unreadable += 1;
            }
            if !change {
                match super::controller::history(&base) {
                    Ok(mut data) => {
                        for mut item in super::metrics::overview(&data) {
                            item["caller"] = json!(owner(&scope));
                            overview.push(item);
                        }
                        if let Some(map) = data["releases"].as_object() {
                            releases.extend(map.values().cloned());
                        }
                        let mut rows = data["operations"].take();
                        for record in rows.as_array_mut().into_iter().flatten() {
                            let view = operation_view(record, &data, owner(&scope));
                            programs.push((scope.clone(), record.take(), view));
                        }
                        // Bound the private metric inputs to the same window as the display.
                        programs
                            .sort_by_key(|(_, v, _)| std::cmp::Reverse(v["submitted_ms"].as_u64()));
                        programs.truncate(32);
                    }
                    Err(_) => unreadable += 1,
                }
            }
            let folder = paths::confined_join(&root, &Path::new(&scope).join("jobs"))?;
            if !folder.try_exists().map_err(error)? {
                continue;
            }
            for entry in fs::read_dir(&folder).map_err(error)? {
                let entry = entry.map_err(error)?;
                let path = entry.path();
                if path.extension().is_none_or(|s| s != "json") {
                    continue;
                }
                if !entry.file_type().map_err(error)?.is_file() {
                    unreadable += 1;
                    continue;
                }
                let Some(name) = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .filter(|s| crate::skills::valid_name(s))
                else {
                    unreadable += 1;
                    continue;
                };
                let Ok(time) = entry.metadata().and_then(|m| m.modified()) else {
                    unreadable += 1;
                    continue;
                };
                total += 1;
                recent.push(std::cmp::Reverse((time, scope.clone(), name.to_string())));
                if recent.len() > LIMIT {
                    recent.pop();
                }
            }
        }
    }
    let mut jobs = Vec::new();
    for std::cmp::Reverse((_, scope, name)) in recent.into_sorted_vec() {
        let dir = paths::confined_join(&root, Path::new(&scope))?;
        let path = paths::confined_join(&dir, &Path::new("jobs").join(format!("{name}.json")))?;
        let Ok(mut job) = Job::inspect(&path) else {
            unreadable += 1;
            continue;
        };
        let submitted = job.report["submitted_ms"].as_u64().unwrap_or(0);
        // An operator cannot supply a path, caller ID, or sandbox ID. Bind
        // each selection to one enrollment, job and submission.
        let id = hex::encode(Sha256::digest(
            format!("{scope}/{name}/{submitted}").as_bytes(),
        ))[..24]
            .to_string();
        let operation = if job.active() && !job.cancelled() && job.report["stage"] != "cleanup" {
            Some("cancel")
        } else if !job.active()
            && matches!(job.report["cleanup"].as_str(), Some("pending" | "unknown"))
        {
            Some("cleanup")
        } else {
            None
        };
        if change {
            if target != Some(&id) {
                continue;
            }
            if text.starts_with('{') {
                return super::verification::record_review(home, &job, text);
            }
            if operation != Some(text) {
                return Err("job_state_changed".into());
            }
            job.cancel(home, bundle, &dir)?;
            let status = if text == "cancel" {
                "cancellation_requested"
            } else {
                "cleanup_confirmed"
            };
            return Ok(json!({"id": id, "status": status}));
        }
        let label = owner(&scope);
        let mut summary = job.summary(&name);
        job_ids.insert((scope.clone(), name.clone()), id.clone());
        summary["id"] = json!(id);
        summary["caller"] = json!(label);
        summary["local"] = json!(scope == "operator");
        summary["operation"] = json!(operation.filter(|_| controls));
        if job.report.get("verification") == Some(&json!(true)) {
            summary["reason"] = Value::Null;
            summary["steps"] = json!([]);
        } else {
            summary["reason"] = json!(reason(&job.report));
            let steps = job.report["steps"]
                .as_array()
                .into_iter()
                .flatten()
                .take(96);
            summary["steps"] = Value::Array(steps.map(stage_summary).collect());
        }
        jobs.push(summary);
    }
    if change {
        return Err("job_not_found".into());
    }
    // Display labels can coincide, especially after an enrollment is revoked.
    let (metric_inputs, programs): (Vec<_>, Vec<_>) = programs
        .into_iter()
        .map(|(scope, record, mut view)| {
            for step in view["stages"].as_array_mut().into_iter().flatten() {
                step["job_id"] = json!(step["job"]
                    .as_str()
                    .and_then(|name| job_ids.get(&(scope.clone(), name.to_owned()))));
            }
            (record, view)
        })
        .unzip();
    overview.sort_by_key(|v| {
        std::cmp::Reverse((
            v["probe_blocked"] == true
                || v["schedule_blocked"] == true
                || v["decision"] == "paused"
                || v["health"] == "failed"
                || v["service"] == "blocked"
                || matches!(
                    v["incidents"][0]["status"].as_str(),
                    Some("blocked" | "repair_failed")
                ),
            v["checked_ms"].as_u64(),
        ))
    });
    let metrics = permission(home, bundle, "factory.metrics").then(|| {
        super::metrics::with_programs(
            super::metrics::snapshot(&jobs, &metric_inputs, releases.iter()),
            &overview,
        )
    });
    let program_count = overview.len();
    overview.truncate(32);
    let links = interfaces(home);
    let capacity = crate::capacity::current(home);
    let check_routes = ["factory.onboard", "factory.discover", "sandbox.status"]
        .iter()
        .all(|t| permission(home, bundle, t));
    Ok(json!({
        "metrics":metrics,"overview":overview,"program_count":program_count, "operations":programs,"analytics": super::analytics::summarize(&jobs), "jobs": jobs, "telemetry_pending":super::telemetry::pending(home),
        "tier":capacity.tier, "parallel_jobs":capacity.parallel_jobs,"queue_capacity":capacity.queue_capacity,
        "environments": environments,
        "observed_ms": now(),
        "total": total,
        "limit": LIMIT,
        "unreadable": unreadable,
        "runtime": managed::backend(home).ok(),
        "can_check": permission(home, bundle, "sandbox.status"),
        "can_check_routes": check_routes,
        "interfaces_invalid": links.is_err(),
        "interfaces": links.unwrap_or_default(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accept_dashboard_links_without_embedded_credentials() {
        let root = tempfile::tempdir().unwrap();
        let home = Home::new(root.path());
        fs::create_dir(root.path().join("factory")).unwrap();
        let check = |url: &str| {
            fs::write(
                root.path().join("factory/interfaces.json"),
                json!([{"label":"Dashboard","url":url}]).to_string(),
            )
            .unwrap();
            interfaces(&home)
        };
        assert!(check("https://dashboard.example.org/view").is_ok());
        assert!(check("http://[::1]:9100").is_ok());
        for invalid in [
            "http://example.org",
            "https://user:secret@site.org",
            "javascript:alert(1)",
            "https://test.org/?token=x",
            "https://test.org/#secret",
            "http://localhost.example.org",
        ] {
            assert!(check(invalid).is_err());
        }
    }
}
