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
}
impl Gate {
    pub(super) fn valid(&self) -> bool {
        (1..=256).contains(&self.min_samples)
            && self.soak_seconds <= 604800
            && self.max_failure_percent < 100
            && self.max_worker_ms.is_none_or(|n| (1..=120000).contains(&n))
    }
    fn verdict(&self, traffic: &Value, at: u64) -> &'static str {
        let count = traffic["samples"].as_u64().unwrap_or_default();
        let errors = traffic["failed"].as_u64().unwrap_or_default();
        if count < self.min_samples {
            return "collecting";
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
                "worker_execution_failed" | "worker_digest_mismatch"
            ) =>
        {
            true
        }
        Err(e) if e == "output_mismatch" => false, // arbitrary caller expectation
        Err(_) => return Ok(()),
    };
    let _lock = lease(&path.with_extension("lock"))?.ok_or("factory_busy")?;
    let mut live = read(path)?;
    if live["candidate"] != prior["candidate"]
        || live["traffic"]["step"] != prior["traffic"]["step"]
        || live["candidate"].is_null()
    {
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
            .is_some_and(|n| n > limit)
    });
    let seen = window["seen"].as_object_mut().ok_or("invalid_traffic")?;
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
    t["decision"] = json!(gate.verdict(t, now()));
    save(&log, &window)?;
    save(path, &live)
}

pub(super) fn evaluate(r: &mut Value, gate: Option<&Gate>) -> Result<(), String> {
    if let Some(gate) = gate.filter(|_| !r["candidate"].is_null()) {
        if r["traffic"]["step"].is_null() {
            return Err("canary_policy_changed".into());
        }
        let decision = gate.verdict(&r["traffic"], now());
        r["traffic"]["decision"] = json!(decision);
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
