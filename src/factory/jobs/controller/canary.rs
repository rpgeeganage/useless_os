//! Count completed candidate invocations once per rollout step. Neither caller
//! expectations nor a successful synthetic health check count as traffic.
use super::*;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Gate {
    min_samples: u64,
    soak_seconds: u64,
    max_failure_percent: u64,
    max_worker_ms: Option<u64>,
    timeout_seconds: Option<u64>,
    on_timeout: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    recovery_seconds: Option<u64>,
}
impl Gate {
    pub(super) fn valid(&self) -> bool {
        (1..=256).contains(&self.min_samples)
            && self.soak_seconds <= 604800
            && self.max_failure_percent < 100
            && self
                .timeout_seconds
                .is_none_or(|s| s > self.soak_seconds && s <= 2_592_000)
            && self
                .on_timeout
                .as_deref()
                .is_none_or(|s| self.timeout_seconds.is_some() && matches!(s, "pause" | "rollback"))
            && self.max_worker_ms.is_none_or(|n| (1..=120000).contains(&n))
            && self
                .recovery_seconds
                .is_none_or(|s| s > self.soak_seconds && s <= 2_592_000)
    }
    /// Opt-in recovery binds evidence to one generation and expires stale samples.
    pub(super) fn guarded(&self) -> bool {
        self.recovery_seconds.is_some()
    }
    fn expired(&self, traffic: &Value, at: u64) -> bool {
        self.recovery_seconds.is_some_and(|s| {
            let last = traffic["observed_ms"]
                .as_u64()
                .or_else(|| traffic["started_ms"].as_u64());
            last.and_then(|t| at.checked_sub(t))
                .is_none_or(|age| age > s * 1000)
        })
    }
    pub(super) fn deadline(&self, traffic: &Value) -> Option<u64> {
        Some(
            traffic["started_ms"]
                .as_u64()?
                .saturating_add(1000 * self.timeout_seconds?),
        )
    }
    fn verdict(&self, traffic: &Value, at: u64) -> &'static str {
        let count = traffic["samples"].as_u64().unwrap_or_default();
        let errors = traffic["failed"].as_u64().unwrap_or_default();
        if traffic["decision"] == "paused" {
            return "paused";
        }
        if count < self.min_samples {
            if self.deadline(traffic).is_some_and(|t| at >= t) {
                return if self.on_timeout.as_deref() == Some("pause") {
                    "paused"
                } else {
                    "timed_out"
                };
            }
            return "collecting";
        }
        if self.expired(traffic, at) {
            return "expired";
        }
        if errors * 100 > self.max_failure_percent * count {
            return "degraded";
        }
        if at.saturating_sub(traffic["started_ms"].as_u64().unwrap_or(at))
            < self.soak_seconds * 1000
        {
            return "soaking";
        }
        "ready"
    }
}

pub(super) fn begin(r: &mut Value, name: &Value) {
    r["traffic"] = json!({"step":name,"started_ms":now(),"samples":0,"failed":0,"slow":0,"decision":"collecting"});
}

pub(super) fn bind(r: &mut Value, gate: &Gate, name: &Value) {
    if gate.guarded() {
        r["traffic"]["generation"] = name.clone();
        r["traffic"]["candidate_sha256"] =
            json!(evidence::hash(r["candidate"].to_string().as_bytes()));
    }
}

fn bound(r: &Value) -> bool {
    let t = &r["traffic"];
    t["generation"].is_string()
        && t["generation"] == *generation(r)
        && t["candidate_sha256"] == evidence::hash(r["candidate"].to_string().as_bytes()).as_str()
}

/// Only a replay job that really ran the candidate worker can count.
fn trusted(dir: &Path, prior: &Value, state: &Value, failed: bool) -> Result<bool, String> {
    if state["base"] != *generation(prior) {
        return Ok(false);
    }
    let timeline = &state["timeline"];
    let Some((stage, id)) = ["invoke", "service"]
        .into_iter()
        .find_map(|k| timeline[k]["job"].as_str().map(|id| (k, id)))
    else {
        return Ok(false);
    };
    let expected = evidence::hash(
        json!([state["name"], state["fingerprint"], stage])
            .to_string()
            .as_bytes(),
    );
    let path = file(dir, "jobs", id)?;
    if id != format!("step-{}", &expected[..32]) || !path.try_exists().map_err(error)? {
        return Ok(false);
    }
    let job = Job::inspect(&path)?.report;
    Ok(job["tool"] == "factory.replay"
        && job["cleanup"] == "clear"
        && if failed {
            matches!(job["status"].as_str(), Some("failed" | "completed"))
        } else {
            job["status"] == "completed" && job["output"].is_string()
        })
}

pub(super) fn observe(
    path: &Path,
    dir: &Path,
    name: &str,
    gate: &Gate,
    prior: &Value,
    state: &Value,
    outcome: &Result<String, String>,
) -> Result<(), String> {
    let failed = match outcome {
        Ok(_) => false,
        Err(e)
            if matches!(
                e.as_str(),
                "worker_execution_failed"
                    | "worker_digest_mismatch"
                    | "invalid_service_reply"
                    | "invalid_service_state"
                    | "missing_service_state"
            ) =>
        {
            true
        }
        Err(e) if e == "output_mismatch" => false, // arbitrary caller expectation
        Err(_) => return Ok(()),
    };
    if gate.guarded()
        && (!bound(prior)
            || outcome.as_ref().is_err_and(|e| e == "output_mismatch")
            || !trusted(dir, prior, state, failed)?)
    {
        return Ok(());
    }
    let _lock = lease(&path.with_extension("lock"))?.ok_or("factory_busy")?;
    let mut live = read(path)?;
    if gate.guarded()
        && (!bound(&live)
            || generation(&live) != generation(prior)
            || gate.expired(&live["traffic"], now()))
    {
        return Ok(());
    }
    if live["candidate"] != prior["candidate"]
        || live["traffic"]["step"] != prior["traffic"]["step"]
        || live["candidate"].is_null()
    {
        return Ok(());
    }
    // A late request must not satisfy the minimum after the deadline.
    if matches!(
        gate.verdict(&live["traffic"], now()),
        "timed_out" | "paused"
    ) {
        return Ok(());
    }
    let log = file(dir, "traffic", name)?;
    let mut window = read(&log)?;
    if window["step"] != live["traffic"]["step"] || window.is_null() {
        window = json!({"step":live["traffic"]["step"],"seen":{}});
    }
    let key = state["name"].as_str().ok_or("invalid_operation")?;
    let slow = gate.max_worker_ms.is_some_and(|limit| {
        state["timeline"]["invoke"]["worker_ms"]
            .as_u64()
            .or_else(|| state["timeline"]["service"]["worker_ms"].as_u64())
            .is_some_and(|n| n > limit)
    });
    let seen = window["seen"].as_object_mut().ok_or("invalid_traffic")?;
    let fresh = !seen.contains_key(key);
    // Keep the newest 256 results. Replaying an existing operation cannot
    // increment either counter.
    if !seen.contains_key(key) && seen.len() >= 256 {
        let oldest = seen
            .iter()
            .min_by_key(|(_, v)| v["at"].as_u64())
            .map(|(k, _)| k.clone())
            .ok_or("invalid_traffic")?;
        seen.remove(&oldest);
    }
    seen.entry(key)
        .or_insert_with(|| json!({"at":now(),"failed":failed||slow,"slow":slow}));
    let t = &mut live["traffic"];
    t["samples"] = json!(seen.len());
    t["failed"] = json!(seen.values().filter(|v| v["failed"] == true).count());
    t["slow"] = json!(seen.values().filter(|v| v["slow"] == true).count());
    if gate.guarded() && fresh {
        t["observed_ms"] = json!(now());
    }
    t["decision"] = json!(gate.verdict(t, now()));
    save(&log, &window)?;
    save(path, &live)
}

/// Read-only view of the canary gate for the current generation.
pub(super) fn readiness(r: &Value, gate: Option<&Gate>) -> &'static str {
    let Some(gate) = gate else {
        return "no_gate";
    };
    if r["candidate"].is_null() {
        return "no_canary";
    }
    if r["traffic"]["step"].is_null() || (gate.guarded() && !bound(r)) {
        return "generation_changed";
    }
    gate.verdict(&r["traffic"], now())
}

pub(super) fn evaluate(r: &mut Value, gate: Option<&Gate>) -> Result<(), String> {
    if let Some(gate) = gate.filter(|_| !r["candidate"].is_null()) {
        if r["traffic"]["step"].is_null() {
            return Err("canary_policy_changed".into());
        }
        if gate.guarded() && !bound(r) {
            return Err("canary_generation_changed".into());
        }
        let decision = gate.verdict(&r["traffic"], now());
        r["traffic"]["decision"] = json!(decision);
        if decision == "expired" {
            r["traffic"]["decision"] = json!("paused");
            r["traffic"]["expired"] = json!(true);
        }
        if decision == "timed_out" {
            return Err("canary_timed_out".into());
        }
        if decision == "degraded" {
            return Err("canary_degraded".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sample_time_and_failure_gates_are_independent() {
        let g = Gate {
            min_samples: 4,
            soak_seconds: 60,
            max_failure_percent: 25,
            max_worker_ms: Some(20),
            timeout_seconds: None,
            on_timeout: None,
            recovery_seconds: None,
        };
        let mut t = json!({"started_ms":200,"samples":3,"failed":1});
        assert_eq!(g.verdict(&t, 99999), "collecting");
        t["samples"] = json!(4);
        assert_eq!(g.verdict(&t, 60199), "soaking");
        assert_eq!(g.verdict(&t, 60200), "ready");
        t["failed"] = json!(2);
        assert_eq!(g.verdict(&t, 60200), "degraded");
    }
    #[test]
    fn traffic_deadline_never_promotes_an_unsampled_worker() {
        let mut gate: Gate = serde_json::from_value(json!({"minSamples":2,"soakSeconds":10,
            "maxFailurePercent":5,"timeoutSeconds":30}))
        .unwrap();
        assert!(gate.valid());
        let mut traffic = json!({"started_ms":100,"samples":1});
        assert_eq!(gate.verdict(&traffic, 30099), "collecting");
        assert_eq!(gate.verdict(&traffic, 30100), "timed_out");
        gate.on_timeout = Some("pause".into());
        assert_eq!(gate.verdict(&traffic, 30100), "paused");
        traffic["samples"] = json!(2);
        assert_eq!(gate.verdict(&traffic, 30100), "ready");
        gate.timeout_seconds = Some(10);
        assert!(!gate.valid());
        gate.on_timeout = Some("promote".into());
        assert!(!gate.valid());
    }
    #[test]
    fn traffic_is_deduplicated_and_caller_expectations_cannot_trigger_recovery() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        let path = file(dir, "releases", "app").unwrap();
        let mut r = json!({"candidate":{"a":"one"}});
        begin(&mut r, &json!("test"));
        save(&path, &r).unwrap();
        let gate = Gate {
            min_samples: 2,
            soak_seconds: 0,
            max_failure_percent: 0,
            max_worker_ms: Some(10),
            timeout_seconds: None,
            on_timeout: None,
            recovery_seconds: None,
        };
        for _ in 0..2 {
            observe(
                &path,
                dir,
                "app",
                &gate,
                &r,
                &json!({"name":"one"}),
                &Err("output_mismatch".into()),
            )
            .unwrap();
        }
        observe(
            &path,
            dir,
            "app",
            &gate,
            &r,
            &json!({"name":"two","timeline":{"invoke":{"worker_ms":11}}}),
            &Ok("ok".into()),
        )
        .unwrap();
        let mut live = read(&path).unwrap();
        assert_eq!(live["traffic"]["samples"], 2);
        assert_eq!(live["traffic"]["failed"], 1);
        assert_eq!(
            evaluate(&mut live, Some(&gate)).unwrap_err(),
            "canary_degraded"
        );
    }
}
