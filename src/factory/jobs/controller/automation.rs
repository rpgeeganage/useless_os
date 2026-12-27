//! Persist only fixed diagnostics. Keep paths, goals, responses and raw errors private.
use super::*;

pub(super) fn advice(reason: &str) -> &'static str {
    match reason {
        "schedule_changed" | "program_changed" | "workflow_changed" | "policy_changed" => {
            "renegotiate"
        }
        "factory_busy" | "factory_queue_full" | "job_running" | "job_being_submitted" => {
            "check_capacity"
        }
        "release_changed" | "rollout_in_progress" => "inspect_release",
        "program_budget_exhausted"
        | "storage_budget_exhausted"
        | "unpriced_agent"
        | "resource_limit"
        | "program_timeout" => "check_budget",
        "unhealthy_release"
        | "health_check_failed"
        | "worker_execution_failed"
        | "worker_digest_mismatch"
        | "output_mismatch"
        | "canary_degraded" => "inspect_incident",
        "caller_revoked" | "policy_denied" | "feature_disabled" => "check_authorization",
        "cleanup_required" => "check_cleanup",
        _ => "inspect_operation",
    }
}

fn block(v: &mut Value, reason: &str, maintenance: bool) {
    let reason = if reason.starts_with("policy_denied") {
        "policy_denied"
    } else if reason.len() <= 64 && reason.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') {
        reason
    } else {
        "automation_failed"
    };
    v["blocked"] = json!(true);
    v["reason"] = json!(reason);
    v["next_action"] = json!(advice(reason));
    v["blocked_ms"] = json!(now());
    if maintenance {
        v["enabled"] = json!(false);
    }
}

impl Context<'_> {
    pub(super) fn refresh(&self, section: &str, name: &str, v: &mut Value) -> Result<(), String> {
        let maintenance = section == "schedules";
        if v["blocked"] == true || (maintenance && v["enabled"] != true) || v["next_ms"].is_null() {
            return Ok(());
        }
        let before = v.clone();
        let result = (|| -> Result<(), String> {
            let (p, digest) = Program::load(self.home, name)?;
            let home = &p.isolation.scope(self.home);
            guard(
                home,
                self.bundle,
                if maintenance {
                    "factory.schedule"
                } else {
                    "factory.rollout"
                },
            )?;
            let pin = p.identity(home, &digest)?;
            if v["pin"] != pin || v["policy"] != self.bundle.policy_hash {
                return Err("schedule_changed".into());
            }
            if maintenance {
                if let Some(last) = v["last_operation"].as_str() {
                    let prev = read(&file(self.dir, "operations", last)?)?;
                    if prev.is_null() {
                        return Err("operation_missing".into());
                    }
                    v["last_status"] = prev["status"].clone();
                    match prev["status"].as_str() {
                        Some("completed") => v["last_success_ms"] = prev["finished_ms"].clone(),
                        Some("failed") => {
                            return Err(prev["reason"]
                                .as_str()
                                .unwrap_or("operation_failed")
                                .to_owned())
                        }
                        _ => {}
                    }
                }
            }
            Ok(())
        })();
        if let Err(reason) = result {
            block(v, &reason, maintenance);
        }
        if *v != before {
            save(&file(self.dir, section, name)?, v)?;
        }
        Ok(())
    }

    pub(super) fn tick(&self, section: &str, name: &str) -> Result<(), String> {
        let path = file(self.dir, section, name)?;
        let before = read(&path)?;
        if before["blocked"] == true || before["retry_ms"].as_u64().is_some_and(|t| t > now()) {
            return Ok(());
        }
        if let Err(reason) = self.due(section, name) {
            let Some(_guard) = lease(&path.with_extension("lock"))? else {
                return Ok(());
            };
            let mut v = read(&path)?;
            if v["last_operation"] != before["last_operation"] || v["next_ms"] != before["next_ms"]
            {
                return Ok(());
            }
            let n = v["timer_retries"].as_u64().unwrap_or_default();
            if matches!(
                reason.as_str(),
                "factory_busy" | "factory_queue_full" | "job_being_submitted"
            ) && n < 5
            {
                v["timer_retries"] = json!(n + 1);
                v["retry_ms"] = json!(now() + (5000u64 << n));
                v["next_action"] = json!("wait_for_retry");
            } else {
                block(&mut v, &reason, section == "schedules");
            }
            save(&path, &v)?;
        }
        Ok(())
    }
}

pub(super) fn cleared(v: &mut Value) {
    for key in [
        "timer_retries",
        "retry_ms",
        "blocked_ms",
        "next_action",
        "reason",
        "last_probe_error",
    ] {
        if let Some(map) = v.as_object_mut() {
            map.remove(key);
        }
    }
    v["blocked"] = json!(false);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blocked_timer_stops_and_withholds_details() {
        let mut v = json!({"enabled":true,"last_success_ms":125});
        block(&mut v, "schedule_changed", true);
        assert_eq!(v["enabled"], false);
        assert_eq!(v["next_action"], "renegotiate");
        assert_eq!(v["last_success_ms"], 125);
        cleared(&mut v);
        assert_eq!(v["blocked"], false);
        assert!(v["reason"].is_null());
        block(&mut v, "read failed /private/sensitive", false);
        assert!(!v.to_string().contains("sensitive"));
    }
}
