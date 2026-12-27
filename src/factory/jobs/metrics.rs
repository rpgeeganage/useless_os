//! Pull metrics are bounded gauges. Only fixed keys and numbers leave here.
//! No dynamic label values, worker strings, project or caller identifiers.
use super::*;

pub(super) fn snapshot<'a>(
    jobs: &[Value],
    operations: &[Value],
    releases: impl Iterator<Item = &'a Value>,
) -> Value {
    let a = analytics::summarize(jobs);
    let mut gauges = json!({});
    for key in [
        "window",
        "terminal",
        "verified_clear",
        "verified_percent",
        "retried",
        "recovered",
        "cleanup_pending",
        "export_attention",
        "estimated_cost_micros",
        "priced_jobs",
        "unpriced_agent_jobs",
    ] {
        if a[key].is_number() {
            gauges[format!("jobs_{key}")] = a[key].clone();
        }
    }
    for backend in analytics::BACKENDS {
        let runtime = &a["runtimes"][backend];
        for field in ["jobs", "verified_clear"] {
            if let Some(n) = runtime[field].as_u64() {
                gauges[format!("sandbox_{backend}_{field}")] = json!(n);
            }
        }
        for field in ["execution_ms", "cpu_usec", "memory_peak_bytes"] {
            for metric in ["samples", "mean", "p95"] {
                if let Some(n) = runtime[field][metric].as_u64() {
                    gauges[format!("sandbox_{backend}_{field}_{metric}")] = json!(n);
                }
            }
        }
    }
    for kind in ["queue", "execution"] {
        for metric in ["p95_ms", "mean_ms", "samples"] {
            if let Some(n) = a[kind][metric].as_u64() {
                gauges[format!("{kind}_{metric}")] = json!(n);
            }
        }
    }
    for state in [
        "queued",
        "running",
        "waiting",
        "completed",
        "cancelled",
        "interrupted",
        "failed",
    ] {
        for (prefix, rows) in [("jobs", jobs), ("operations", operations)] {
            gauges[format!("{prefix}_{state}")] =
                json!(rows.iter().filter(|v| v["status"] == state).count());
        }
    }
    gauges["operations_window"] = json!(operations.len());
    // Use the same population for both denominators. Failed attempts count
    // toward cost. A missing price must never make a change look cheaper.
    let mut cost = 0u64;
    let mut unpriced = false;
    let mut delivered = 0u64;
    let mut finished = 0u64;
    for v in operations
        .iter()
        .filter(|v| v["action"] == "factory.objective" && !v["finished_ms"].is_null())
    {
        finished += 1;
        if v["status"] == "completed"
            && v["stage"] != "already-installed"
            && v["changes"].as_object().is_some_and(|m| !m.is_empty())
        {
            delivered += 1;
        }
        for step in v["timeline"]
            .as_object()
            .into_iter()
            .flat_map(|m| m.values())
        {
            unpriced |= step["agent_calls"].as_u64().unwrap_or(0) > 0
                && step["estimated_cost_micros"].is_null();
            cost = cost.saturating_add(step["estimated_cost_micros"].as_u64().unwrap_or(0));
        }
    }
    gauges["objectives_finished"] = json!(finished);
    gauges["objectives_accepted"] = json!(delivered);
    if let Some(rate) = (100 * delivered).checked_div(finished) {
        gauges["objectives_accepted_percent"] = json!(rate);
    }
    if let Some(unit) = cost.checked_div(delivered).filter(|_| !unpriced) {
        gauges["cost_per_accepted_change_micros"] = json!(unit);
    }
    for outcome in ["hit", "stored", "bypassed"] {
        gauges[format!("cache_{outcome}")] =
            json!(jobs.iter().filter(|v| v["build_cache"] == outcome).count());
    }
    for key in ["integration_passed", "mutations_killed"] {
        gauges[key] = json!(jobs
            .iter()
            .filter_map(|v| v["quality"][key].as_u64())
            .fold(0u64, u64::saturating_add));
    }
    for stage in [
        "prepare", "verify", "accept", "probe", "recovery", "rollback", "invoke",
    ] {
        let ms = operations
            .iter()
            .flat_map(|v| v["timeline"].as_object().into_iter().flatten())
            .filter(|(k, _)| k.split('-').next() == Some(stage))
            .filter_map(|(_, value)| value["duration_ms"].as_u64())
            .chain(
                operations
                    .iter()
                    .flat_map(|v| v["stages"].as_array().into_iter().flatten())
                    .filter(|s| {
                        s["stage"].as_str().and_then(|n| n.split('-').next()) == Some(stage)
                    })
                    .filter_map(|s| s["duration_ms"].as_u64()),
            )
            .fold(0u64, u64::saturating_add);
        gauges[format!("stage_{stage}_ms")] = json!(ms);
    }
    let at = now();
    let mut release_counts = [0u64; 6];
    for r in releases {
        release_counts[0] += 1;
        release_counts[1] += u64::from(!r["candidate"].is_null());
        release_counts[5] +=
            u64::from(!r["candidate"].is_null() && r["traffic"]["decision"] == "paused");
        release_counts[2] += u64::from(r["health"] == "failed");
        release_counts[3] += u64::from(r["health"] == "rolled_back");
        release_counts[4] += u64::from(
            r["next_ms"]
                .as_u64()
                .is_some_and(|v| v.saturating_add(5000) < at),
        );
    }
    for (key, count) in [
        "configured",
        "canary",
        "failed",
        "rolled_back",
        "probe_overdue",
        "paused",
    ]
    .iter()
    .zip(release_counts)
    {
        gauges[format!("releases_{key}")] = json!(count);
    }
    json!({"observed_ms":at,"gauges":gauges})
}

// Derive operator and caller gauges from exactly the same minimal projection.
pub(super) fn overview(history: &Value) -> Vec<Value> {
    let operations = history["operations"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let keys = ["releases", "schedules", "budgets", "lifecycle"]
        .iter()
        .flat_map(|&key| {
            history[key]
                .as_object()
                .into_iter()
                .flat_map(|m| m.keys().map(String::as_str))
        })
        .chain(
            operations
                .iter()
                .filter(|v| v["service"].is_object())
                .filter_map(|v| v["program"].as_str()),
        )
        .collect::<std::collections::BTreeSet<_>>();
    let today = now() / 86_400_000;
    keys.into_iter().map(|name| {
        let r = &history["releases"][name];
        let s = &history["schedules"][name];
        let b = &history["budgets"][name];
        let budget = (b["day"] == today).then(|| json!({
            "calls": b["calls"], "unpriced_calls": b["unpriced_calls"],
            "cost_micros": b["cost_micros"], "objectives": b["objectives"]
        }));
        let incidents = r["incidents"].as_array().into_iter().flatten().take(8).map(|i|
            json!({"cause":i["cause"],"recovery":i["recovery"],"status":i["status"],
                "detected_ms":i["detected_ms"],"verified_ms":i["verified_ms"]})
        ).collect::<Vec<_>>();
        let t = &r["traffic"];
        let mut ops = operations.iter().filter(|v| v["program"] == name);
        // The latest service result in this window is an observation, not a live probe.
        let service = ops.clone().find(|v| v["service"]["status"].is_string()).unwrap_or(&Value::Null);
        let backup = ops.clone().find(|v| v["service"]["backup"].is_object() && v["status"]=="completed").unwrap_or(&Value::Null);
        let last = ops.next().unwrap_or(&Value::Null);
        let blocked = [s,r].into_iter().find(|v| v["blocked"] == true);
        let action = &blocked.unwrap_or(last)["next_action"];
        let app=&history["lifecycle"][name];
        json!({"program":name,"lifecycle":app["state"],"environment":last.get("environment").unwrap_or(&app["environment"]),
            "storage":service["service"]["storage"],"restore_drill":backup["service"]["backup"]["restore_drill"],
            "health":r["health"],"percent":r["percent"],"checked_ms":r["checked_ms"],
            "probe_blocked":r["blocked"]==true,"schedule_blocked":s["blocked"]==true,
            "schedule_kind":s["last_kind"], "schedule_status":s["last_status"],
            "backup_operation":backup["service"]["backup_action"], "backup_ms":backup["finished_ms"],
            "schedule_enabled":s["enabled"],"schedule_success_ms":s["last_success_ms"],
            "blocker":blocked.map(|v|&v["reason"]),"next_action":action,"incidents":incidents,
            "service":service["service"]["status"],"service_observed_ms":service["finished_ms"],
            "budget":budget,"samples":t["samples"],"failed":t["failed"],"slow":t["slow"],"decision":t["decision"]})
    }).collect()
}

pub(super) fn with_programs(mut metrics: Value, rows: &[Value]) -> Value {
    let gauges = &mut metrics["gauges"];
    for (key, field) in [
        ("schedules_blocked", "schedule_blocked"),
        ("probes_blocked", "probe_blocked"),
    ] {
        gauges[key] = json!(rows.iter().filter(|v| v[field] == true).count());
    }
    for (key, field) in [
        ("canary_samples", "samples"),
        ("canary_failures", "failed"),
        ("canary_slow", "slow"),
    ] {
        gauges[key] = json!(rows
            .iter()
            .filter_map(|v| v[field].as_u64())
            .fold(0u64, u64::saturating_add));
    }
    for field in ["calls", "unpriced_calls", "cost_micros", "objectives"] {
        gauges[format!("daily_reserved_{field}")] = json!(rows
            .iter()
            .filter_map(|v| v["budget"][field].as_u64())
            .fold(0u64, u64::saturating_add));
    }
    for state in ["active", "blocked", "stopped"] {
        gauges[format!("services_last_{state}")] =
            json!(rows.iter().filter(|v| v["service"] == state).count());
    }
    for state in [
        "pending",
        "blocked",
        "repaired",
        "repair_failed",
        "restored",
        "validating",
        "superseded",
    ] {
        gauges[format!("incidents_{state}")] = json!(rows
            .iter()
            .flat_map(|v| v["incidents"].as_array().into_iter().flatten())
            .filter(|i| i["status"] == state)
            .count());
    }
    metrics
}
pub(super) fn extract(root: &Path, dir: &Path) -> Result<Value, String> {
    let jobs = super::list(root)?;
    let history = controller::history(dir)?;
    Ok(with_programs(
        snapshot(
            jobs["jobs"].as_array().ok_or("invalid_jobs")?,
            history["operations"]
                .as_array()
                .ok_or("invalid_operations")?,
            history["releases"]
                .as_object()
                .ok_or("invalid_releases")?
                .values(),
        ),
        &overview(&history),
    ))
}

pub(crate) fn prometheus(snapshot: &Value) -> Result<String, String> {
    use std::fmt::Write;
    let stamp = snapshot["observed_ms"]
        .as_u64()
        .ok_or("missing_observation_time")?;
    let mut text =
        format!("# TYPE useless_factory_observed_ms gauge\nuseless_factory_observed_ms {stamp}\n");
    for (key, value) in snapshot["gauges"].as_object().ok_or("missing_metrics")? {
        if !key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        {
            return Err("invalid_metric_name".into());
        }
        let number = value.as_u64().ok_or("invalid_metric_value")?;
        writeln!(
            text,
            "# TYPE useless_factory_{key} gauge\nuseless_factory_{key} {number}"
        )
        .map_err(error)?;
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cost_includes_failed_work_and_omits_unknown_prices() {
        let mut rows = vec![
            json!({"action":"factory.objective","finished_ms":1,"changes":{"app":"job"},"status":"completed","timeline":{"verify":{"estimated_cost_micros":120}}}),
            json!({"action":"factory.objective","finished_ms":1,"status":"failed","timeline":{"verify":{"estimated_cost_micros":30,"agent_calls":1}}}),
        ];
        let metrics = snapshot(&[], &rows, std::iter::empty());
        assert_eq!(metrics["gauges"]["cost_per_accepted_change_micros"], 150);
        assert_eq!(metrics["gauges"]["objectives_accepted_percent"], 50);
        rows[1]["timeline"]["verify"]["estimated_cost_micros"] = Value::Null;
        assert!(snapshot(&[], &rows, std::iter::empty())["gauges"]
            ["cost_per_accepted_change_micros"]
            .is_null());
    }

    #[test]
    fn program_gauges_mask_names_and_private_details() {
        let h = json!({"schedules":{"secret":{"blocked":true}},"releases":{"secret":{"incidents":[{"status":"repaired","operation":"secret"}],"traffic":{"samples":3,"failed":1}}},
        "operations":[{"program":"secret","finished_ms":200,"service":{"status":"stopped"},"output":"secret"},
            {"program":"secret","finished_ms":100,"service":{"status":"active"}}],
        "budgets":{"secret":{"day":now()/86400000,"cost_micros":7,"reservations":{"secret":true}}}});
        let rows = overview(&h);
        assert!(rows[0]["budget"]["reservations"].is_null());
        assert_eq!(rows[0]["service_observed_ms"], 200);
        assert!(rows[0]["output"].is_null());
        let m = with_programs(json!({"observed_ms":1,"gauges":{}}), &rows);
        let text = prometheus(&m).unwrap();
        assert!(!text.contains("secret"));
        for s in [
            "schedules_blocked 1",
            "incidents_repaired 1",
            "services_last_active 0",
            "services_last_stopped 1",
            "canary_samples 3",
            "daily_reserved_cost_micros 7",
        ] {
            assert!(text.contains(s));
        }
    }

    #[test]
    fn metrics_have_no_untrusted_dimensions_or_false_latency() {
        let empty = snapshot(&[], &[], std::iter::empty());
        assert!(empty["gauges"]["queue_p95_ms"].is_null());
        assert!(empty["gauges"]["jobs_verified_percent"].is_null());
        let jobs = [
            json!({"stage":"secret","name":"secret","status":"failed","output":"secret","cleanup":"unknown","build_cache":"hit",
            "submitted_ms":1,"started_ms":3,"finished_ms":33,"quality":{"mutations_killed":2}}),
        ];
        let ops = [
            json!({"status":"running","name":"secret","timeline":{"verify-secret":{"duration_ms":123}}}),
        ];
        let metrics = snapshot(
            &jobs,
            &ops,
            [&json!({"health":"rolled_back","next_ms":1,"current":{"secret":"secret"}})]
                .into_iter(),
        );
        let text = prometheus(&metrics).unwrap();
        assert!(!text.contains("secret") && !metrics.to_string().contains("secret"));
        for line in [
            "releases_rolled_back 1",
            "releases_probe_overdue 1",
            "jobs_failed 1",
            "stage_verify_ms 123",
            "jobs_cleanup_pending 1",
            "cache_hit 1",
            "execution_p95_ms 30",
            "mutations_killed 2",
            "queue_p95_ms 2",
        ] {
            assert!(text.contains(&format!("useless_factory_{line}\n")));
        }
        assert!(prometheus(&json!({"gauges":{"x\nbad":1}})).is_err());
    }
}
