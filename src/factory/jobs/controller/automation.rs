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
        "release_changed"
        | "rollout_in_progress"
        | "transition_uncertain"
        | "canary_generation_changed" => "inspect_release",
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
        | "canary_degraded"
        | "canary_timed_out"
        | "rollback_target_unavailable" => "inspect_incident",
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
                        Some("failed" | "cancelled") => {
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

/// Stop timers after an outcome that cannot be safely retried.
pub(super) fn uncertain(reason: &str) -> bool {
    !matches!(
        reason,
        "output_mismatch"
            | "worker_execution_failed"
            | "worker_digest_mismatch"
            | "canary_degraded"
            | "canary_timed_out"
            | "service_health_failed"
            | "invalid_service_reply"
            | "health_check_failed"
    )
}

pub(super) fn freeze(dir: &Path, program: &str, reason: &str) -> Result<(), String> {
    let path = file(dir, "releases", program)?;
    let _lock = lease(&path.with_extension("lock"))?.ok_or("factory_busy")?;
    let mut v = read(&path)?;
    if v.is_object() {
        block(&mut v, reason, false);
        v["next_ms"] = Value::Null;
        save(&path, &v)?;
    }
    Ok(())
}

impl Operation<'_> {
    /// Resume only when a recorded intent provably left the release untouched.
    pub(super) fn reconcile_transition(&self, r: &Value) -> Result<(), String> {
        let Some(intent) = self.state.get("transition") else {
            return Ok(());
        };
        if intent["base"] == *generation(r) && intent["previous"] == r["last_operation"] {
            return Ok(());
        }
        freeze(self.dir, &self.request.program, "transition_uncertain")?;
        Err("transition_uncertain".into())
    }

    /// Another unresolved write for this program must settle before a switch.
    pub(super) fn settle_writes(&self) -> Result<(), String> {
        for name in records(self.dir, "pending")? {
            if self.state["name"] == name.as_str() {
                continue;
            }
            let other = read(&file(self.dir, "operations", &name)?)?;
            if other["finished_ms"].is_null()
                && other["program"] == self.request.program.as_str()
                && (other.get("transition").is_some()
                    || other["reason"] == "service_commit_uncertain"
                    || other["request"]["op"] == "service-restore"
                    || (other["request"]["op"] == "request"
                        && other["timeline"].get("service").is_some()))
            {
                return Err("factory_busy".into());
            }
        }
        Ok(())
    }

    /// Probe the exact fallback before relying on a new generation.
    pub(super) fn test_rollback_target(&mut self, target: &Value) -> Result<(), String> {
        for k in &self.program.pipelines {
            let Some(id) = target[k].as_str() else {
                return Err("rollback_target_unavailable".into());
            };
            let path = file(self.dir, "jobs", id)?;
            if !path.try_exists().map_err(error)? {
                return Err("rollback_target_unavailable".into());
            }
            let job = Job::inspect(&path)?;
            let checked = evidence::verified(self.home, &job)
                .and_then(|a| evidence::check_publication(self.home, self.bundle, &a));
            if checked.is_err() {
                return Err("rollback_target_unavailable".into());
            }
        }
        match self.probes(target, "target") {
            Err(e) if !uncertain(&e) => Err("rollback_target_unavailable".into()),
            other => other,
        }
    }

    pub(super) fn intend(&mut self, live: &Value, next: &Value) -> Result<(), String> {
        let target = json!({"current":next["current"],"candidate":next["candidate"],"percent":next["percent"]});
        if self
            .state
            .get("transition")
            .is_some_and(|intent| intent["target"] != target)
        {
            return Err("transition_uncertain".into());
        }
        self.state["transition"] =
            json!({"base":generation(live),"previous":live["last_operation"],"target":target});
        save(self.path, &self.state)
    }
}

// Only change approved manifests on a signed active release from this exact
// workflow. Never let a builder's repair broaden an unattended dependency edit.
impl Operation<'_> {
    pub(super) fn dependency_target(
        &self,
        current: &Value,
    ) -> Result<(String, managed::workspace::Changes, bool), String> {
        let name = self.program.pipelines[0].clone();
        let (spec, pin, _) = workflow::definition(self.home, &name)?;
        let builder = spec.source.build_name();
        let allowed: &[&str] = match builder.as_str() {
            Some("python") => &["requirements.txt"],
            Some("rust") => &["Cargo.toml", "Cargo.lock"],
            Some("node") => &["package.json", "package-lock.json"],
            Some("go") => &["go.mod", "go.sum"],
            _ => return Err("unsupported_dependency_manifest".into()),
        };
        let targets = self
            .request
            .files
            .get(&name)
            .ok_or("missing_dependency_target")?;
        if targets.keys().any(|k| !allowed.contains(&k.as_str())) {
            return Err("unsupported_dependency_manifest".into());
        }
        let job = Job::inspect(&file(
            self.dir,
            "jobs",
            current[&name].as_str().ok_or("no_active_release")?,
        )?)?;
        if job.report["workflow_sha256"] != pin {
            return Err("baseline_changed".into());
        }
        let mut files = evidence::verified(self.home, &job)?.files;
        let unchanged = targets.iter().all(|(k, v)| files.get(k) == Some(v));
        files.extend(targets.clone());
        Ok((name, files, unchanged))
    }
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

#[cfg(test)]
mod recovery_tests {
    use super::*;
    use fixture::{writes, Fixture};

    fn canary() -> Fixture {
        let f = Fixture::new(
            json!({"pipelines":["web"],"isolation":"container","rollout":[50,100],
            "probeSeconds":60,"health":{"web":{"input":"ok","expect":"ok"}},
            "canary":{"minSamples":1,"soakSeconds":0,"maxFailurePercent":0,"recoverySeconds":120}}),
        );
        assert_eq!(f.deploy("base")["status"], "completed");
        assert_eq!(f.deploy("next")["status"], "completed");
        assert_eq!(f.release()["traffic"]["generation"], "next");
        f
    }

    fn sample_name(f: &Fixture, prefix: &str) -> String {
        let r = f.release();
        (0..1000)
            .map(|i| format!("{prefix}{i}"))
            .find(|n| route(&r, n) == &r["candidate"])
            .unwrap()
    }

    fn edit(f: &Fixture, change: impl FnOnce(&mut Value)) {
        let mut r = f.release();
        change(&mut r);
        save(&file(&f.dir, "releases", "app").unwrap(), &r).unwrap();
    }

    #[test]
    fn uos_b06_interrupted_promotion_commits_once_after_restart() {
        for point in ["before", "after"] {
            let f = canary();
            let prior = f.release();
            f.invoke(&sample_name(&f, "ok"));
            let start = writes();
            f.crash(point, "go", "advance");
            let saved = read(&file(&f.dir, "operations", "go").unwrap()).unwrap();
            assert_eq!(saved["transition"]["base"], "next");
            assert!(saved["finished_ms"].is_null());
            let done = f.resume("go");
            assert_eq!(done["status"], "completed", "{done}");
            assert_eq!(f.rollout("go", "advance")["status"], "completed");
            let r = f.release();
            assert_eq!(r["current"], prior["candidate"]);
            assert_eq!(r["previous"], prior["current"]);
            assert_eq!(writes() - start, 1);
        }
    }

    #[test]
    fn uos_b06_repeated_failures_roll_back_once() {
        let f = canary();
        let prior = f.release();
        let bad = prior["candidate"]["web"].as_str().unwrap().to_owned();
        f.worker(move |_, change, input| {
            if change == bad && input == "traffic" {
                Err("worker_execution_failed".into())
            } else {
                Ok(input.to_owned())
            }
        });
        let name = sample_name(&f, "bad");
        f.invoke(&name);
        f.invoke(&name);
        assert_eq!(f.release()["traffic"]["failed"], 1);
        let start = writes();
        f.crash("after", "watch", "advance");
        assert_eq!(f.resume("watch")["status"], "failed");
        assert_eq!(f.rollout("again", "advance")["reason"], "no_canary");
        let r = f.release();
        assert_eq!(writes() - start, 1);
        assert_eq!(r["current"], prior["current"]);
        assert_eq!(r["health"], "rolled_back");
        assert_eq!(r["incidents"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn uos_b06_unsampled_stale_or_foreign_evidence_stays_blocked() {
        let f = canary();
        let prior = f.release();
        assert_eq!(f.rollout("empty", "advance")["status"], "completed");
        assert_eq!(f.release()["candidate"], prior["candidate"]);
        let gate: canary::Gate = serde_json::from_value(json!({"minSamples":1,"soakSeconds":0,
            "maxFailurePercent":0,"recoverySeconds":120}))
        .unwrap();
        let path = file(&f.dir, "releases", "app").unwrap();
        canary::observe(
            &path,
            &f.dir,
            "app",
            &gate,
            &prior,
            &json!({"name":"forged","base":"next"}),
            &Ok("x".into()),
        )
        .unwrap();
        let mut foreign = prior.clone();
        foreign["generation"] = json!("older");
        foreign["traffic"]["generation"] = json!("older");
        canary::observe(
            &path,
            &f.dir,
            "app",
            &gate,
            &foreign,
            &json!({"name":"late","base":"older"}),
            &Ok("x".into()),
        )
        .unwrap();
        assert_eq!(f.release()["traffic"]["samples"], 0);

        f.invoke(&sample_name(&f, "one"));
        assert_eq!(f.release()["traffic"]["decision"], "ready");
        edit(&f, |r| r["traffic"]["observed_ms"] = json!(now() - 121_000));
        f.rollout("stale", "advance");
        let r = f.release();
        assert_eq!(r["candidate"], prior["candidate"]);
        assert_eq!(r["traffic"]["held"], "canary_expired");
        assert!(r["next_ms"].is_null());
        assert_eq!(r["incidents"][0]["cause"], "canary_expired");
    }

    #[test]
    fn uos_b06_unknown_transition_is_never_retried() {
        let f = canary();
        f.invoke(&sample_name(&f, "ok"));
        f.crash("before", "go", "advance");
        assert_eq!(f.rollout("other", "check")["reason"], "factory_busy");
        edit(&f, |r| r["last_operation"] = json!("elsewhere"));
        let before = f.release();
        let start = writes();
        assert_eq!(f.resume("go")["reason"], "transition_uncertain");
        let r = f.release();
        assert_eq!(r["current"], before["current"]);
        assert_eq!(r["blocked"], true);
        edit(&f, |r| r["next_ms"] = json!(1));
        f.tick();
        assert_eq!(writes(), start);

        let f = canary();
        f.worker(|_, _, _| Err("sandbox_lost".into()));
        edit(&f, |r| r["next_ms"] = json!(1));
        f.tick();
        let r = f.release();
        assert_eq!(r["blocked"], true, "{r}");
        let ops = records(&f.dir, "operations").unwrap().len();
        f.tick();
        assert_eq!(records(&f.dir, "operations").unwrap().len(), ops);
    }

    #[test]
    fn uos_b06_missing_rollback_target_stops_promotion() {
        let f = canary();
        let prior = f.release();
        f.invoke(&sample_name(&f, "ok"));
        let target = file(&f.dir, "jobs", prior["current"]["web"].as_str().unwrap()).unwrap();
        let artifact = target.with_extension("artifact");
        let kept = fs::read(&artifact).unwrap();
        fs::remove_file(&artifact).unwrap();
        f.rollout("go", "advance");
        let r = f.release();
        assert_eq!(r["current"], prior["current"]);
        assert_eq!(r["candidate"], prior["candidate"]);
        assert_eq!(r["incidents"][0]["cause"], "rollback_target_unavailable");
        assert_eq!(r["incidents"][0]["status"], "blocked");
        fs::write(&artifact, kept).unwrap();
        let again = f.deploy("recover");
        assert_eq!(again["status"], "completed", "{again}");
        let r = f.release();
        assert_eq!(r["current"], prior["current"]);
        assert_eq!(r["traffic"]["generation"], "recover");
        assert_eq!(r["incidents"][0]["status"], "superseded");
    }
}
