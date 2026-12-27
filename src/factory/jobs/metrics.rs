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
    let mut release_counts = [0u64; 5];
    for r in releases {
        release_counts[0] += 1;
        release_counts[1] += u64::from(!r["candidate"].is_null());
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
    ]
    .iter()
    .zip(release_counts)
    {
        gauges[format!("releases_{key}")] = json!(count);
    }
    json!({"observed_ms":at,"gauges":gauges})
}

pub(super) fn extract(root: &Path, dir: &Path) -> Result<Value, String> {
    let jobs = super::list(root)?;
    let history = controller::history(dir)?;
    Ok(snapshot(
        jobs["jobs"].as_array().ok_or("invalid_jobs")?,
        history["operations"]
            .as_array()
            .ok_or("invalid_operations")?,
        history["releases"]
            .as_object()
            .ok_or("invalid_releases")?
            .values(),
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
