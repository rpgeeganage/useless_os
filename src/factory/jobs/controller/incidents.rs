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

impl Context<'_> {
    pub(super) fn repair(&self, name: &str, v: &Value) -> Result<(), String> {
        let incident = &v["incidents"][0];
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
                save(&path, &live)?;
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
