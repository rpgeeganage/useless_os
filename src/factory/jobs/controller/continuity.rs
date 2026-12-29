//! Read-only projections of rollout readiness, recovery and incident delivery.
use super::*;

fn code(value: &Value) -> Value {
    match value.as_str() {
        Some(s)
            if !s.is_empty()
                && s.len() <= 64
                && s.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-'
                }) =>
        {
            json!(s)
        }
        Some(_) => json!("unknown"),
        None => Value::Null,
    }
}

pub(in crate::factory::jobs) fn readiness(
    home: &Home,
    bundle: &Bundle,
    dir: &Path,
    name: &str,
) -> Result<Value, String> {
    guard(home, bundle, "factory.negotiate")?;
    let (p, _) = Program::load(home, name)?;
    let scoped = p.isolation.scope(home);
    let r = read(&file(dir, "releases", name)?)?;
    let recoverable = r["current"].is_object() && {
        let set = &r["current"];
        p.pipelines.iter().all(|k| {
            set[k].as_str().is_some_and(|id| {
                file(dir, "jobs", id)
                    .and_then(|path| Job::inspect(&path))
                    .and_then(|job| evidence::verified(&scoped, &job))
                    .and_then(|a| evidence::check_publication(&scoped, bundle, &a))
                    .is_ok()
            })
        })
    };
    let age = p.probe_seconds.unwrap_or(0) * 1000;
    let health = match r["last_success_ms"].as_u64() {
        None => "missing",
        Some(_) if r["health"] != "passed" => "unhealthy",
        Some(at) if age == 0 || now().checked_sub(at).is_none_or(|d| d > age) => "expired",
        Some(_) => "observed",
    };
    Ok(json!({
        "generation": code(generation(&r)),
        "merge": plan::merge_states(&scoped, bundle, name, &p),
        "health": health,
        "canary": canary::readiness(&r, p.canary.as_ref()),
        "rollback_target": if recoverable { "known" } else { "unavailable" },
        "rollout_allowed": guard(home, bundle, "factory.rollout").is_ok()
            && guard(&scoped, bundle, "factory.rollout").is_ok(),
    }))
}

/// Bounded recovery status for one durable operation of this caller.
pub(super) fn recovery(dir: &Path, name: &str) -> Result<Value, String> {
    let v = read(&file(dir, "operations", name)?)?;
    if v.is_null() {
        return Err("operation_not_found".into());
    }
    let program = v["program"].as_str().ok_or("invalid_program")?;
    let r = read(&file(dir, "releases", program)?)?;
    let status = v["status"].as_str().unwrap_or("unknown");
    let reason = v["reason"].as_str().unwrap_or_default();
    let open = v["finished_ms"].is_null();
    let uncertain = matches!(reason, "transition_uncertain" | "service_commit_uncertain")
        || (v.get("transition").is_some() && v.get("release").is_none())
        || !matches!(
            status,
            "queued"
                | "running"
                | "waiting"
                | "cancellation_requested"
                | "completed"
                | "failed"
                | "cancelled"
        );
    let effects = if uncertain {
        "unknown"
    } else if open {
        "pending"
    } else {
        "settled"
    };
    let mut blockers = Vec::new();
    if !reason.is_empty() {
        blockers.push(json!({"reason": code(&v["reason"]), "next": automation::advice(reason)}));
    }
    Ok(json!({
        "operation": name,
        "program": program,
        "status": code(&v["status"]),
        "generation": code(generation(&r)),
        "effects": effects,
        "blockers": blockers,
        "readback_required": effects != "settled",
        "replay_allowed": false,
    }))
}

/// Delivery state of one incident owned by this caller scope.
pub(super) fn incident(home: &Home, dir: &Path, program: &str) -> Result<Value, String> {
    let r = read(&file(dir, "releases", program)?)?;
    let found = r["incidents"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|i| i["escalation"]["id"].is_string())
        .ok_or("incident_not_found")?;
    let id = found["escalation"]["id"].as_str().unwrap_or_default();
    let entry = telemetry::incident(home, dir, id).ok().flatten();
    let state = entry
        .as_ref()
        .and_then(|e| e["delivery"].as_str())
        .unwrap_or("unqueued");
    let state = if state == "sending" {
        "uncertain"
    } else {
        state
    };
    Ok(json!({
        "incident": id,
        "program": program,
        "operation": code(&found["operation"]),
        "cause": code(&found["cause"]),
        "status": code(&found["status"]),
        "delivery": code(&json!(state)),
        "received": state == "delivered",
        "attempts": entry.as_ref().map_or(json!(0), |e| e["attempts"].clone()),
        "next": "inspect_incident",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use fixture::Fixture;

    fn put(f: &Fixture, path: &str, value: &Value) {
        save(&f.home.root.join("factory").join(path), value).unwrap();
    }

    fn native(
        f: &Fixture,
        action: &str,
        name: &str,
        op: &str,
        input: Value,
    ) -> Result<Value, String> {
        let body = json!({"workflow":"rollout-rehearsal","ref":"app","op":op,"input":input});
        crate::factory::jobs::execute(
            &f.home,
            &f.bundle,
            &f.dir,
            action,
            Some(name),
            &body.to_string(),
        )
        .map(|v| v["result"].clone())
    }

    #[test]
    fn uos_n12_rehearsal_requires_each_state_and_rolls_back_once() {
        let f = Fixture::new(
            json!({"pipelines":["web"],"isolation":"container","environment":"staging",
            "probeSeconds":600,"health":{"web":{"input":"ok","expect":"ok"}},
            "mergedSource":{"repoId":7,"maxAgeSeconds":600}}),
        );
        let (rev, archive) = ("a".repeat(40), "b".repeat(64));
        let payload =
            json!({"kind":"useless.os/verification/v1","job":"post-merge","attempt":"1".repeat(64),
            "repo_id":7,"change":42,"base_revision":"f".repeat(40),"base_archive":"0".repeat(64),
            "head_revision":rev,"head_archive":archive,"suite":"suite","version":"1",
            "policy":f.bundle.policy_hash,"dependency":"2".repeat(64),"runtime":"3".repeat(64),
            "requested_engine":"container","observed_engine":"container","attempt_number":1,
            "verdict":"pass","cleanup":"clear","completed":2})
            .to_string();
        let (signature, public_key) = evidence::sign_payload(&f.home, &payload).unwrap();
        put(
            &f,
            "verification/receipts/post-merge.json",
            &json!({"payload":payload,"signature":signature,"public_key":public_key}),
        );
        let merge = json!({"state":"merged","repo_id":7,"change":42,"method":"squash","proposed":"e".repeat(40),
            "revision":rev,"archive_sha256":archive,"observed_ms":now(),"receipt":"post-merge",
            "approval":{"program":"app","environment":"staging","isolation":"container","archive_sha256":archive}});
        put(&f, "merges/app.json", &merge);
        put(
            &f,
            "native/rollout-rehearsal/app.json",
            &json!({"roles":{"rehearser":["operator"]},"data":{"program":"app","max_age":600}}),
        );
        let before = native(&f, "factory.progress", "s", "status", json!({})).unwrap();
        assert_eq!(before["states"]["health"], "missing");
        assert_eq!(before["states"]["rollback_target"], "unavailable");
        assert_eq!(f.deploy("base")["status"], "completed");
        let live = f.release();
        let ready = native(&f, "factory.progress", "s", "status", json!({})).unwrap();
        assert_eq!(ready["blocked"], json!([]), "{ready}");
        assert_eq!(ready["states"]["review_eligibility"], "not_configured");

        let change = json!({"generation":"base","revision":rev,"archive_sha256":archive});
        let rehearse = |name: &str, input: &Value| {
            native(&f, "factory.objective", name, "rehearse", input.clone())
        };
        assert_eq!(rehearse("r0", &change).unwrap_err(), "sample_required");
        let sample = |healthy: bool, at: u64| {
            put(
                &f,
                "native-remote/rollout-rehearsal/app.json",
                &json!({"sample":{"revision":rev,"healthy":healthy,"at":at}}),
            )
        };
        sample(true, now() / 1000 - 1000);
        assert_eq!(rehearse("r0", &change).unwrap_err(), "sample_required");
        sample(true, now() / 1000);
        let mut other = change.clone();
        other["archive_sha256"] = json!("c".repeat(64));
        assert_eq!(rehearse("r0", &other).unwrap_err(), "content_changed");
        let mut unapproved = merge.clone();
        unapproved["approval"] = Value::Null;
        put(&f, "merges/app.json", &unapproved);
        assert!(rehearse("r0", &change).unwrap_err().starts_with("blocked_"));
        let view = native(&f, "factory.progress", "s", "status", json!({})).unwrap();
        assert_eq!(view["states"]["rollout_authorized"], "missing");
        assert_eq!(view["rehearsal"]["transitions"], 0);
        put(&f, "merges/app.json", &merge);

        let started = rehearse("r1", &change).unwrap();
        let journal = f.dir.join("native/r1.json");
        let mut saved = read(&journal).unwrap();
        saved["status"] = json!("pending");
        save(&journal, &saved).unwrap();
        assert_eq!(
            native(&f, "factory.progress", "r1", "resume", json!({})).unwrap()["state"],
            "uncertain"
        );
        assert_eq!(rehearse("r1", &change).unwrap(), started);
        assert_eq!(started["rehearsal"]["transitions"], 1);

        sample(false, now() / 1000);
        let back = native(
            &f,
            "factory.objective",
            "o1",
            "observe",
            json!({"generation":"r1"}),
        )
        .unwrap();
        let again = native(
            &f,
            "factory.objective",
            "o2",
            "observe",
            json!({"generation":"o1"}),
        )
        .unwrap();
        assert_eq!(back["rehearsal"]["rollbacks"], 1);
        assert_eq!(again["rehearsal"]["rollbacks"], 1);
        assert_eq!(f.release(), live);
    }

    #[test]
    fn uos_n13_recovery_and_incident_status_stay_scoped() {
        let f = Fixture::new(
            json!({"pipelines":["web"],"isolation":"container","rollout":[50,100],
            "probeSeconds":60,"escalate":true,"health":{"web":{"input":"ok","expect":"ok"}},
            "canary":{"minSamples":1,"soakSeconds":0,"maxFailurePercent":0,"recoverySeconds":120}}),
        );
        assert_eq!(f.deploy("base")["status"], "completed");
        let ask = |name: &str, text: &str| {
            execute(
                &f.home,
                &f.bundle,
                &f.dir,
                "factory.progress",
                Some(name),
                text,
            )
        };
        let done = ask("base", "recovery").unwrap();
        assert_eq!(done["effects"], "settled");
        assert_eq!(done["generation"], "base");
        assert_eq!(f.deploy("next")["status"], "completed");
        f.worker(|_, _, _| Ok("SECRET wrong".into()));
        f.crash("after", "watch", "advance");
        let open = ask("watch", "recovery").unwrap();
        assert_eq!(open["effects"], "unknown");
        assert_eq!(open["readback_required"], true);
        assert_eq!(open["replay_allowed"], false);
        f.resume("watch");
        let incident = ask("app", "incident").unwrap();
        assert_eq!(incident["delivery"], "queued");
        assert_eq!(incident["received"], false);
        telemetry::drain_incidents_with(&f.home, &f.bundle, now(), |_| {
            Err("endpoint_failed".into())
        });
        let lost = ask("app", "incident").unwrap();
        assert_eq!(lost["delivery"], "uncertain");
        assert_eq!(lost["received"], false);
        assert_eq!(lost["incident"], incident["incident"]);
        assert!(!lost.to_string().contains("SECRET"));
        let other = f.home.root.join("factory/installed/caller-other");
        assert_eq!(
            execute(
                &f.home,
                &f.bundle,
                &other,
                "factory.progress",
                Some("app"),
                "incident"
            )
            .unwrap_err(),
            "incident_not_found"
        );
        assert_eq!(
            execute(
                &f.home,
                &f.bundle,
                &other,
                "factory.progress",
                Some("watch"),
                "recovery"
            )
            .unwrap_err(),
            "operation_not_found"
        );

        let path = file(&f.dir, "operations", "watch").unwrap();
        let mut saved = read(&path).unwrap();
        saved["reason"] = json!("transition_uncertain");
        save(&path, &saved).unwrap();
        assert_eq!(ask("watch", "recovery").unwrap()["effects"], "unknown");
        assert_eq!(ask("watch", "recovery").unwrap()["effects"], "unknown");
    }
}
