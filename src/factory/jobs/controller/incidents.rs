//! Recovery always re-enters the normal delivery path with owner-defined
//! inputs. One repair is permitted per independently deployed release.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Repair {
    pub(super) goal: String,
    #[serde(default)]
    pub(super) files: Files,
}

pub(super) fn record(r: &mut Value, state: &Value, reason: Option<&str>, enabled: bool) {
    let repair = state["maintenance"] == "repair";
    let name = &state["name"];
    let mut history = r["incidents"].as_array().cloned().unwrap_or_default();
    if let Some(reason) = reason {
        if r["health"] == "failed"
            && history
                .first()
                .is_some_and(|e| e["status"] == "blocked" && e["cause"] == reason)
        {
            return;
        }
        let can_repair = enabled && r["repair_used"] != true && r["candidate"].is_null();
        let id = evidence::hash(
            json!([name, state["pin"], state["program"]])
                .to_string()
                .as_bytes(),
        );
        let mut incident = json!({"operation":name,"cause":reason,"detected_ms":now(),"recovery":r["health"],
            "status":if can_repair{"pending"}else if r["health"]=="rolled_back"{"restored"}else{"blocked"}});
        let repeated = history.iter().filter(|e| e["cause"] == reason).count();
        let stage = state["timeline"]
            .as_object()
            .into_iter()
            .flat_map(|m| m.iter())
            .find(|(_, s)| s["status"] == "failed")
            .and_then(|(k, _)| k.split('-').next())
            .filter(|k| {
                matches!(
                    *k,
                    "verify" | "prepare" | "accept" | "probe" | "invoke" | "recovery" | "rollback"
                )
            });
        incident["diagnosis"] = json!({"earlier_matches":repeated,"failed_stage":stage,
            "traffic_samples":r["traffic"]["samples"],"traffic_failures":r["traffic"]["failed"],
            "previous_components":r["previous"].as_object().map(|m|m.len())});
        if can_repair {
            incident["repair"] = json!(format!("repair-{}", &id[..28]));
            r["repair_used"] = json!(true);
        }
        if let Some(last) = history.first_mut().filter(|e| e["status"] == "validating") {
            last["status"] = json!("repair_failed");
        }
        history.insert(0, incident);
        history.truncate(8);
    } else {
        if state["action"] == "factory.objective" && !repair {
            r["repair_used"] = json!(false);
        }
        if let Some(last) = history.first_mut() {
            if repair && last["repair"] == *name {
                last["status"] = json!(if r["candidate"].is_null() {
                    "repaired"
                } else {
                    "validating"
                });
                last["verified_ms"] = json!(now());
                last["repair_changes"] = state["changes"].clone();
            } else if last["status"] == "validating" && r["candidate"].is_null() {
                last["status"] = json!(if last["repair_changes"] == r["current"] {
                    "repaired"
                } else {
                    "repair_failed"
                });
                last["verified_ms"] = json!(now());
            } else if matches!(
                last["status"].as_str(),
                Some("pending" | "blocked" | "repair_failed")
            ) && r["health"] == "passed"
                && (state["action"] == "factory.objective" || state["request"]["op"] == "rollback")
            {
                last["status"] = json!("superseded");
            }
        }
    }
    r["incidents"] = json!(history);
}

fn unresolved(incident: &Value) -> bool {
    matches!(
        incident["status"].as_str(),
        Some("blocked" | "repair_failed")
    )
}

/// Fix one escalation identity for each program, generation and failure.
pub(super) fn mark(scope: &Path, program: &str, r: &mut Value, state: &Value) {
    if !unresolved(&r["incidents"][0]) || r["incidents"][0]["escalation"].is_object() {
        return;
    }
    let cause = r["incidents"][0]["cause"]
        .as_str()
        .unwrap_or("unknown")
        .to_owned();
    let base = state.get("base").unwrap_or(generation(r)).clone();
    let set = evidence::hash(json!([r["current"], r["candidate"]]).to_string().as_bytes());
    let repeated = r["incidents"]
        .as_array()
        .into_iter()
        .flatten()
        .skip(1)
        .any(|e| {
            unresolved(e)
                && e["cause"] == cause.as_str()
                && e["escalation"]["workers"] == set.as_str()
        });
    if repeated {
        if let Some(history) = r["incidents"].as_array_mut() {
            history.remove(0);
        }
        return;
    }
    let owner = scope
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    let id = evidence::hash(json!([owner, program, base, cause]).to_string().as_bytes());
    let incident = &mut r["incidents"][0];
    let evidence_ref = evidence::hash(
        json!([id, incident["operation"], incident["repair"]])
            .to_string()
            .as_bytes(),
    );
    incident["escalation"] = json!({"id":id,"generation":base,"workers":set,
        "evidence":evidence_ref,"next_action":"inspect_incident"});
    r["repair_used"] = json!(true);
}

/// Mirror unresolved escalations into the outbox. Safe to repeat after a restart.
pub(super) fn sync(home: &Home, scope: &Path, program: &str) -> Result<(), String> {
    let release = file(scope, "releases", program)?;
    let r = read(&release)?;
    for incident in r["incidents"].as_array().into_iter().flatten() {
        let mark = &incident["escalation"];
        let (true, Some(id)) = (unresolved(incident), mark["id"].as_str()) else {
            continue;
        };
        let cause = incident["cause"]
            .as_str()
            .filter(|c| c.len() <= 64 && c.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'))
            .unwrap_or("unknown");
        let event = json!({"kind":"factory.incident","program":program,"failure":cause,
            "generation":evidence::hash(mark["generation"].to_string().as_bytes()),
            "status":incident["status"],"evidence":mark["evidence"],"next_action":"inspect_incident"});
        telemetry::escalate(
            home,
            &release,
            r["policy"].as_str().unwrap_or_default(),
            id,
            &event,
        )?;
    }
    Ok(())
}

/// Attach the current delivery state for the owning scope's readback.
pub(super) fn readback(home: &Home, scope: &Path, view: &mut Value) -> Result<(), String> {
    for release in view["releases"]
        .as_object_mut()
        .into_iter()
        .flat_map(|m| m.values_mut())
    {
        for incident in release
            .get_mut("incidents")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            let Some(id) = incident["escalation"]["id"].as_str() else {
                continue;
            };
            incident["escalation"]["delivery"] = match telemetry::incident(home, scope, id) {
                Ok(Some(found)) => {
                    json!({"state":found["delivery"],"attempts":found["attempts"],"event":found["event"]})
                }
                _ => json!({"state":"unqueued"}),
            };
        }
    }
    Ok(())
}

impl Context<'_> {
    pub(super) fn repair(&self, name: &str, v: &Value) -> Result<(), String> {
        let incident = &v["incidents"][0];
        if incident["escalation"].is_object() {
            return Err("incident_changed".into());
        }
        let (program, digest) = Program::load(self.home, name)?;
        let home = &program.isolation.scope(self.home);
        guard(home, self.bundle, "factory.schedule")?;
        let pin = program.identity(home, &digest)?;
        if v["pin"] != pin || v["policy"] != self.bundle.policy_hash {
            return Err("schedule_changed".into());
        }
        let task = program.repair.ok_or("repair_disabled")?;
        let reason = incident["cause"].as_str().ok_or("missing_incident")?;
        let prompt=format!("Verified program failure: {reason}. Diagnostics {}. Recheck the original health contract.",incident["diagnosis"]);
        let req = RequestData {
            program: name.to_owned(),
            program_sha256: Some(pin),
            isolation: Some(program.isolation),
            goal: if task.goal.len() + prompt.len() < 4096 {
                format!("{}\n{prompt}", task.goal)
            } else {
                format!(
                    "{}\nVerified program failure: {reason}. Recheck the original health contract.",
                    task.goal
                )
            },
            files: task.files,
            deploy: true,
            ..Default::default()
        };
        let id = incident["repair"].as_str().ok_or("missing_incident")?;
        let result = self.start("factory.objective", id, req, Some("repair"))?;
        if matches!(result["status"].as_str(), Some("failed" | "cancelled")) {
            let path = file(self.dir, "releases", name)?;
            let _guard = lease(&path.with_extension("lock"))?.ok_or("factory_busy")?;
            let mut live = read(&path)?;
            if live["incidents"][0]["repair"] == id && live["incidents"][0]["status"] == "pending" {
                live["incidents"][0]["status"] = json!("repair_failed");
                live["incidents"][0]["next_action"] = result["next_action"].clone();
                let escalating = Program::load(self.home, name).is_ok_and(|(p, _)| p.escalate);
                if escalating {
                    mark(self.dir, name, &mut live, &Value::Null);
                }
                save(&path, &live)?;
                if escalating {
                    let _ = sync(self.home, self.dir, name);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repair_cannot_trigger_a_repair_loop() {
        let mut r = json!({"health":"rolled_back"});
        let first = json!({"name":"outage","program":"demo"});
        record(&mut r, &first, Some("worker_execution_failed"), true);
        assert_eq!(r["incidents"][0]["status"], "pending");
        let repair = json!({"name":r["incidents"][0]["repair"],"maintenance":"repair"});
        r["health"] = json!("passed");
        record(&mut r, &repair, None, true);
        assert_eq!(r["incidents"][0]["status"], "repaired");
        r["health"] = json!("failed");
        record(
            &mut r,
            &json!({"name":"again"}),
            Some("output_mismatch"),
            true,
        );
        assert_eq!(r["incidents"][0]["status"], "blocked");
        assert!(r["incidents"][0]["repair"].is_null());
    }
}

#[cfg(test)]
mod escalation_tests {
    use super::*;
    use fixture::Fixture;

    fn outage(repair: bool) -> Fixture {
        let mut program = json!({"pipelines":["web"],"isolation":"container","probeSeconds":60,
            "escalate":true,"health":{"web":{"input":"ok","expect":"ok"}}});
        if repair {
            program["repair"] = json!({"goal":"SECRET repair"});
        }
        let f = Fixture::new(program);
        assert_eq!(f.deploy("first")["status"], "completed");
        assert_eq!(f.deploy("second")["status"], "completed");
        f.worker(|_, _, _| Ok("SECRET wrong".into()));
        assert_eq!(f.rollout("outage", "check")["status"], "failed");
        f
    }

    fn events(f: &Fixture) -> Vec<PathBuf> {
        fs::read_dir(f.home.root.join("factory/outbox"))
            .map(|d| {
                d.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|s| s == "json"))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn progress(f: &Fixture) -> Value {
        execute(&f.home, &f.bundle, &f.dir, "factory.progress", None, "").unwrap()
    }

    fn escalation(f: &Fixture) -> Value {
        progress(f)["releases"]["app"]["incidents"][0]["escalation"].clone()
    }

    #[test]
    fn uos_b07_outage_keeps_one_incident_across_sink_failure_and_restart() {
        let f = outage(false);
        let first = escalation(&f);
        let id = first["id"].as_str().unwrap().to_owned();
        assert_eq!(first["delivery"]["state"], "queued");
        assert_eq!(
            first["delivery"]["event"]["next_action"],
            "inspect_incident"
        );
        assert_eq!(first["delivery"]["event"]["evidence"], first["evidence"]);
        assert_eq!(events(&f).len(), 1);
        assert_eq!(telemetry::pending(&f.home), 0);

        f.rollout("again", "check");
        save(
            &f.home.root.join("factory/incidents.json"),
            &json!({"url":"https://collector.example.org/incidents"}),
        )
        .unwrap();
        telemetry::retry(&f.home);
        assert_eq!(escalation(&f)["delivery"]["state"], "queued");

        let at = now();
        let mut seen = vec![];
        telemetry::drain_incidents_with(&f.home, &f.bundle, at, |body| {
            seen.push(body["id"].clone());
            Err("unavailable".into())
        });
        fs::remove_file(&events(&f)[0]).unwrap();
        assert_eq!(escalation(&f)["delivery"]["state"], "unqueued");
        sync(&f.home, &f.dir, "app").unwrap();
        telemetry::drain_incidents_with(&f.home, &f.bundle, at, |_| Err("unavailable".into()));
        for t in [at + 1_000, at + 60_000, at + 120_000] {
            telemetry::drain_incidents_with(&f.home, &f.bundle, t, |body| {
                seen.push(body["id"].clone());
                Ok(json!({"acknowledged":body["id"]}))
            });
        }
        sync(&f.home, &f.dir, "app").unwrap();
        assert_eq!(seen, vec![json!(id), json!(id)]);
        assert_eq!(events(&f).len(), 1);
        let view = progress(&f);
        assert_eq!(
            view["releases"]["app"]["incidents"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(escalation(&f)["delivery"]["state"], "delivered");
        let stored = fs::read_to_string(&events(&f)[0]).unwrap();
        assert!(!stored.contains("SECRET") && !stored.contains("change"));
    }

    #[test]
    fn uos_b07_failed_repair_escalates_once_without_another_repair() {
        let f = outage(true);
        assert_eq!(f.release()["incidents"][0]["status"], "pending");
        assert!(events(&f).is_empty());
        f.tick();
        let escalated = escalation(&f);
        assert!(escalated["id"].is_string(), "{}", f.release());
        let operations = records(&f.dir, "operations").unwrap().len();
        let mut r = f.release();
        r["next_ms"] = Value::Null;
        save(&file(&f.dir, "releases", "app").unwrap(), &r).unwrap();
        supervise(&f.home);
        f.tick();
        assert_eq!(records(&f.dir, "operations").unwrap().len(), operations);
        f.rollout("later", "check");
        let r = f.release();
        assert!(r["incidents"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["status"] != "pending"));
        assert_eq!(r["repair_used"], true);
        assert_eq!(events(&f).len(), 1);
    }

    #[test]
    fn uos_b07_uncertain_delivery_and_unrelated_callers() {
        let f = outage(false);
        let id = escalation(&f)["id"].as_str().unwrap().to_owned();
        let at = now();
        telemetry::drain_incidents_with(&f.home, &f.bundle, at, |_| Err("endpoint_failed".into()));
        telemetry::drain_incidents_with(&f.home, &f.bundle, at + 60_000, |_| {
            Ok(json!({"acknowledged":id}))
        });
        assert_eq!(escalation(&f)["delivery"]["state"], "uncertain");

        fs::create_dir_all(f.home.secrets_dir()).unwrap();
        fs::write(f.home.secrets_dir().join("auth.pass"), "fixture-pass\n").unwrap();
        crate::auth::enroll_local(&f.home, &["other".into()]).unwrap();
        let enrolled = crate::auth::enrollment_labels(&f.home)
            .unwrap()
            .into_keys()
            .next()
            .unwrap();
        let other = caller::with_caller(Some(enrolled), || {
            let dir = crate::factory::directory(&f.home).unwrap();
            assert_eq!(telemetry::incident(&f.home, &dir, &id).unwrap(), None);
            assert_eq!(
                execute(
                    &f.home,
                    &f.bundle,
                    &dir,
                    "factory.progress",
                    Some("outage"),
                    ""
                )
                .unwrap_err(),
                "operation_not_found"
            );
            execute(&f.home, &f.bundle, &dir, "factory.progress", None, "").unwrap()
        });
        assert!(!other.to_string().contains(&id));
        assert_eq!(other["releases"], json!({}));
    }
}
