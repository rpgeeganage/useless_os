//! Persist only the filtered OTLP payloads. Retry from the first unacknowledged signal.
use super::{error, evidence, integrations, lease, now, workflow::device_file, Job};
use crate::{
    bundle::Bundle,
    caller, capacity, paths,
    state::{write_private, Home},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn otlp(report: &Value, id: &str) -> Value {
    let millis = report["finished_ms"].as_u64().unwrap_or_default();
    let label = |key: &str, value: &str| json!({"key":key,"value":{"stringValue":value}});
    let number = |key: &str, value: u64| json!({"key":key,"value":{"intValue":value.to_string()}});
    let string = |key: &str| report[key].as_str().unwrap_or("unknown");
    let correlation = label("factory.job_id", id);
    let mut attrs = vec![
        correlation.clone(),
        label("factory.tool", string("tool")),
        label("factory.backend", string("backend")),
        label("factory.status", string("status")),
        label("factory.cleanup", string("cleanup")),
        label("factory.stage", string("stage")),
        label("factory.verification", string("verification")),
        number(
            "factory.duration_ms",
            millis.saturating_sub(report["submitted_ms"].as_u64().unwrap_or(millis)),
        ),
        number("factory.attempts", report["attempt"].as_u64().unwrap_or(1)),
    ];
    for field in ["artifact_sha256", "workflow_sha256", "policy_sha256"] {
        if let Some(digest) = report[field].as_str() {
            attrs.push(label(&format!("factory.{field}"), digest));
        }
    }
    let mut records = vec![
        json!({"timeUnixNano":format!("{millis}000000"),"body":{"stringValue":"factory.job"},"attributes":attrs}),
    ];
    for step in report["steps"].as_array().into_iter().flatten() {
        let at = step["at_ms"].as_u64().unwrap_or(millis);
        let status = step["status"]
            .as_str()
            .filter(|s| {
                matches!(
                    *s,
                    "completed"
                        | "created"
                        | "passed"
                        | "removed"
                        | "failed"
                        | "verified"
                        | "signed"
                        | "confirmed"
                        | "pinned"
                        | "tested"
                        | "built"
                        | "uploaded"
                        | "tests_failed"
                        | "execution_failed"
                        | "output_mismatch"
                        | "installed"
                        | "matched"
                        | "generated"
                        | "staged"
                        | "ran"
                        | "ready"
                )
            })
            .unwrap_or("unknown");
        records.push(
            json!({"timeUnixNano":format!("{at}000000"),"body":{"stringValue":"factory.stage"},
            "attributes":[correlation,label("factory.action",step["action"].as_str().unwrap_or("unknown")),
            label("factory.status",status),
            number("factory.duration_ms",step["duration_ms"].as_u64().unwrap_or_default())]}),
        );
    }
    json!({"resourceLogs":[{"resource":{"attributes":[label("service.name","useless-os")]},
        "scopeLogs":[{"scope":{"name":"useless.factory"},"logRecords":records}]}]})
}

fn signals(home: &Home, report: &Value, id: &str, extended: bool) -> Vec<(String, Value)> {
    let logs = otlp(report, id);
    if !extended {
        return vec![("logs".into(), logs)];
    }
    let data = &logs["resourceLogs"][0];
    let scope = &data["scopeLogs"][0];
    let resource = &data["resource"];
    let end = report["finished_ms"].as_u64().unwrap_or_default();
    let start = report["submitted_ms"].as_u64().unwrap_or(end).min(end);
    let nanos = |n: u64| format!("{n}000000");
    let capacity = capacity::current(home);
    let gauge = |name: &str, unit: &str, value: u64| json!({"name":format!("factory.{name}"),"unit":unit,"gauge":{"dataPoints":[{"timeUnixNano":nanos(end),"asDouble":value as f64}]}});
    let mut gauges = vec![
        gauge("job.duration", "ms", end - start),
        gauge("job.attempts", "1", report["attempt"].as_u64().unwrap_or(1)),
        gauge(
            "job.agent_calls",
            "1",
            report["agent_calls"].as_u64().unwrap_or_default(),
        ),
        gauge("device.cpus", "1", capacity.cpu_count as u64),
        gauge("device.memory", "By", capacity.ram_kb.saturating_mul(1024)),
        gauge("device.disk.free", "By", capacity.disk_free_bytes),
    ];
    if let Some(cost) = report["estimated_cost_micros"].as_u64() {
        gauges.push(gauge("job.estimated_cost_micros", "1", cost));
    }
    let metrics = json!({"resourceMetrics":[{"resource":resource,"scopeMetrics":[{"scope":scope["scope"],"metrics":gauges}]}]});
    let trace = hex::encode(rand::random::<[u8; 16]>());
    let span_id = || hex::encode(rand::random::<[u8; 8]>());
    let root = span_id();
    let mut spans = vec![
        json!({"name":"factory.job","kind":1,"traceId":trace,"spanId":root,
        "startTimeUnixNano":nanos(start),"endTimeUnixNano":nanos(end),
        "attributes":scope["logRecords"][0]["attributes"],
        "status":{"code":if report["status"]=="completed"{1}else{2}}}),
    ];
    for record in scope["logRecords"].as_array().into_iter().flatten().skip(1) {
        let attrs = &record["attributes"];
        let millis = |v: &Value| {
            v.as_str()
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or_default()
        };
        let at = (millis(&record["timeUnixNano"]) / 1_000_000).clamp(start, end);
        let elapsed = millis(&attrs[3]["value"]["intValue"]);
        spans.push(json!({"name":attrs[1]["value"]["stringValue"],"kind":1,"traceId":trace,
            "parentSpanId":root,"spanId":span_id(),"attributes":attrs,
            "startTimeUnixNano":nanos(at.saturating_sub(elapsed).max(start)),"endTimeUnixNano":nanos(at)}));
    }
    let traces = json!({"resourceSpans":[{"resource":resource,"scopeSpans":[{"scope":scope["scope"],"spans":spans}]}]});
    vec![
        ("logs".into(), logs),
        ("metrics".into(), metrics),
        ("traces".into(), traces),
    ]
}

#[derive(Serialize, Deserialize)]
struct Delivery {
    job: PathBuf,
    submitted_ms: u64,
    config: String,
    policy: String,
    remaining: Vec<(String, Value)>,
    failures: u32,
    next_ms: u64,
}

const MAX_PENDING: usize = 128;

fn folder(home: &Home) -> Result<PathBuf, String> {
    paths::confined_join(&home.root, Path::new("factory/outbox"))
}

pub(super) fn pending(home: &Home) -> usize {
    folder(home)
        .and_then(|dir| fs::read_dir(dir).map_err(error))
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.path().extension().is_some_and(|v| v == "json"))
                .take(MAX_PENDING)
                .count()
        })
        .unwrap_or_default()
}

fn partial(reply: &Value) -> bool {
    let value = &reply["partialSuccess"];
    !value.is_null()
        && (!value.is_object()
            || value["errorMessage"]
                .as_str()
                .is_some_and(|s| !s.is_empty())
            || ["rejectedLogRecords", "rejectedSpans", "rejectedDataPoints"]
                .iter()
                .any(|key| {
                    let n = &value[*key];
                    !n.is_null() && n != 0 && n != "0"
                }))
}

impl Delivery {
    fn save(&self, path: &Path) -> Result<(), String> {
        write_private(path, &serde_json::to_string(self).map_err(error)?).map_err(error)
    }

    fn deliver(
        &mut self,
        home: &Home,
        bundle: &Bundle,
        path: &Path,
    ) -> Result<&'static str, String> {
        while let Some((signal, payload)) = self.remaining.first() {
            if !capacity::current(home).active("factory-telemetry")
                || self.policy != bundle.policy_hash
                || !crate::gate::load_vault_bundle(home).is_ok_and(|b| b.policy_hash == self.policy)
            {
                return Ok("disabled");
            }
            match integrations::post(
                home,
                bundle,
                "telemetry",
                payload,
                3,
                Some((signal, &self.config)),
            ) {
                Ok(reply) if partial(&reply) => return Ok("partial"),
                Ok(_) => {
                    self.remaining.remove(0);
                    self.failures = 0;
                    self.save(path)?;
                }
                Err(e) if e == "endpoint_failed" && self.failures < 4 => {
                    self.next_ms = now() + (5000 << self.failures);
                    self.failures += 1;
                    self.save(path)?;
                    return Ok("queued");
                }
                Err(_) => return Ok("failed"),
            }
        }
        Ok("exported")
    }
}

fn enqueue(home: &Home, bundle: &Bundle, job: &Job) -> Result<&'static str, String> {
    if !capacity::current(home).active("factory-telemetry") {
        return Ok("disabled");
    }
    let raw = device_file(home, "factory/telemetry.json", 4096)?;
    let cfg: integrations::Endpoint = serde_json::from_slice(&raw).map_err(error)?;
    let dir = folder(home)?;
    fs::create_dir_all(&dir).map_err(error)?;
    let id = caller::new_id("run");
    let path = dir.join(format!("{id}.json"));
    let mut entry = Delivery {
        job: job.path.strip_prefix(&home.root).map_err(error)?.to_owned(),
        submitted_ms: job.report["submitted_ms"]
            .as_u64()
            .ok_or("job_timestamp_missing")?,
        config: evidence::hash(&raw),
        policy: bundle.policy_hash.clone(),
        remaining: signals(home, &job.report, &id, cfg.extended),
        failures: 0,
        next_ms: 0,
    };
    {
        let _guard = lease(&dir.join("queue.lock"))?.ok_or("outbox_busy")?;
        if pending(home) >= MAX_PENDING {
            return Ok("full");
        }
        entry.save(&path)?;
    }
    // The submitting worker holds this job's lease until the response is saved.
    let state = entry.deliver(home, bundle, &path)?;
    if state != "queued" {
        fs::remove_file(path).map_err(error)?;
    }
    Ok(state)
}

pub(super) fn submit(home: &Home, bundle: &Bundle, job: &Job) -> Option<&'static str> {
    if job.report.get("verification") == Some(&json!(true)) {
        return None;
    }
    home.root
        .join("factory/telemetry.json")
        .exists()
        .then(|| enqueue(home, bundle, job).unwrap_or("failed"))
}

fn retry_one(home: &Home, bundle: &Bundle, path: &Path) -> Result<(), String> {
    let relative = path
        .strip_prefix(&home.root)
        .map_err(error)?
        .to_str()
        .ok_or("outbox_path")?;
    let read = || {
        serde_json::from_slice::<Delivery>(&device_file(home, relative, 1024 * 1024)?)
            .map_err(error)
    };
    let entry = read()?;
    if entry.next_ms > now() {
        return Ok(());
    }
    let job_path = paths::confined_join(&home.root, &entry.job)?;
    if !entry.job.starts_with("factory/installed")
        || entry.job.extension().is_none_or(|s| s != "json")
    {
        return Err("invalid_job_path".into());
    }
    let Some(_lease) = lease(&job_path.with_extension("lease"))? else {
        return Ok(());
    };
    // Re-read after acquiring the lease in case another worker already delivered it.
    let mut current = read()?;
    if current.next_ms > now() || current.job != entry.job {
        return Ok(());
    }
    let mut job = Job::read(&job_path)?;
    if job.active() || job.report["submitted_ms"] != current.submitted_ms {
        return Err("job_changed".into());
    }
    let state = current.deliver(home, bundle, path)?;
    job.report["telemetry"] = json!(state);
    job.save()?;
    if state != "queued" {
        fs::remove_file(path).map_err(error)?;
    }
    Ok(())
}

pub(crate) fn retry(home: &Home) {
    let Ok(dir) = folder(home) else {
        return;
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut queued = entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|s| s == "json"))
        .peekable();
    if queued.peek().is_none() {
        return;
    }
    let Ok(bundle) = crate::gate::load_vault_bundle(home) else {
        return;
    };
    for entry in queued.take(MAX_PENDING) {
        let _ = retry_one(home, &bundle, &entry.path());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinguish_empty_success_from_rejected_records() {
        assert!(!partial(&json!({"partialSuccess":{}})));
        assert!(!partial(&json!({"partialSuccess":{"rejectedSpans":"0"}})));
        assert!(partial(&json!({"partialSuccess":{"rejectedLogRecords":1}})));
        assert!(partial(
            &json!({"partialSuccess":{"rejectedDataPoints":"12"}})
        ));
    }

    #[test]
    fn only_exports_structured_fields() {
        let event = otlp(
            &json!({"finished_ms":125,"name":"private","output":"private","plan":"private","error":"private","tests":"private",
            "steps":[{"action":"holdout","status":"private","duration_ms":45,"output":"private"}]}),
            "test",
        );
        assert!(!event.to_string().contains("private"));
        assert_eq!(
            event["resourceLogs"][0]["scopeLogs"][0]["logRecords"][0]["timeUnixNano"],
            "125000000"
        );
    }
}
