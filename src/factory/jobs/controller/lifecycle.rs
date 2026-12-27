//! Program environments are approved independently. Suspension stops new
//! invocations in this caller scope and preserves the last checked release.
use super::*;

pub(super) fn state(dir: &Path, name: &str) -> Result<String, String> {
    let saved = read(&file(dir, "lifecycle", name)?)?;
    if saved.is_null() {
        return Ok("enabled".into());
    }
    match saved["state"].as_str() {
        Some(v @ ("enabled" | "suspended" | "retired")) => Ok(v.into()),
        _ => Err("invalid_lifecycle".into()),
    }
}
pub(super) fn admits(dir: &Path, name: &str, op: Option<&str>) -> Result<(), String> {
    if !matches!(
        op,
        Some("service-status" | "service-stop" | "service-backup" | "service-verify")
    ) && state(dir, name)? != "enabled"
    {
        return Err("application_inactive".into());
    }
    Ok(())
}
impl Context<'_> {
    pub(super) fn lifecycle(&self, name: &str, text: &str) -> Result<Value, String> {
        let (p, digest) = Program::load(self.home, name)?;
        let scoped = p.isolation.scope(self.home);
        guard(&scoped, self.bundle, "factory.rollout")?;
        guard(&scoped, self.bundle, "factory.schedule")?;
        let pin = p.identity(&scoped, &digest)?;
        let (verb, expected) = text.split_once(':').ok_or("program_pin_required")?;
        if expected != pin {
            return Err("program_changed".into());
        }
        let _admit = lease(&self.dir.join("admission.lock"))?.ok_or("factory_busy")?;
        let current = state(self.dir, name)?;
        let next = match (current.as_str(), verb) {
            ("enabled" | "suspended", "suspend") => "suspended",
            ("enabled" | "suspended", "resume") => "enabled",
            ("suspended" | "retired", "retire") => "retired",
            _ => return Err("invalid_lifecycle_transition".into()),
        };
        for key in records(self.dir, "pending")? {
            let v = read(&file(self.dir, "operations", &key)?)?;
            if v["program"] == name && v["finished_ms"].is_null() {
                return Err("pending_operation".into());
            }
        }
        let row =
            json!({"program":name,"environment":p.environment,"state":next,"updated_ms":now()});
        save(&file(self.dir, "lifecycle", name)?, &row)?;
        Ok(row)
    }
}

pub(super) fn knowledge(home: &Home, dir: &Path, program: &str) -> Result<Value, String> {
    let (p, _) = Program::load(home, program)?;
    let mut out = json!({});
    for k in p.pipelines {
        if workflow::definition(&p.isolation.scope(home), &k)?
            .0
            .requirements()["memory"]
            == true
        {
            out[&k] = memory(dir, &k)?;
        }
    }
    Ok(json!({"program":program,"pipelines":out}))
}

pub(super) fn documentation(
    home: &Home,
    bundle: &Bundle,
    dir: &Path,
    name: &str,
) -> Result<Value, String> {
    let v = read(&file(dir, "operations", name)?)?;
    if v["status"] != "completed" || v["action"] != "factory.objective" {
        return Err("completed_objective_required".into());
    }
    let program = v["program"].as_str().ok_or("invalid_program")?;
    let (p, digest) = Program::load(home, program)?;
    let scoped = p.isolation.scope(home);
    guard(&scoped, bundle, "factory.artifacts")?;
    if v["pin"] != p.identity(&scoped, &digest)? || v["policy"] != bundle.policy_hash {
        return Err("program_changed".into());
    }
    let release = read(&file(dir, "releases", program)?)?;
    let active = release["current"] == v["changes"] && !v["changes"].is_null();
    let mut pages = vec![];
    let mut md=format!("# {program}\n\nEnvironment **{}**. Verified operation `{name}`. Active selection **{active}**.\n\n## Verified components\n",p.environment);
    for k in &p.pipelines {
        let id = v["changes"][k].as_str().ok_or("missing_change")?;
        let job = Job::inspect(&file(dir, "jobs", id)?)?;
        let a = evidence::verified(&scoped, &job)?;
        if job.report["pipeline"] != *k
            || job.report["workflow_sha256"] != workflow::definition(&scoped, k)?.1
        {
            return Err("workflow_changed".into());
        }
        pages.push(json!({"pipeline":k,"job":id,"files":a.files.keys().collect::<Vec<_>>(),"quality":job.report["quality"]}));
        md += &format!(
            "\n- `{k}` passed verification in `{id}` with {} changed files.",
            a.files.len()
        );
    }
    let api = p.service.as_ref().map(service::Service::summary);
    if let Some(s) = &api {
        md+=&format!("\n\n## Agent routes\n\nStorage **{}**. Call `factory.rollout` with `op=request` and an approved key.\n",s["storage"].as_str().ok_or("invalid_storage")?);
        for route in s["routes"].as_array().ok_or("invalid_routes")? {
            md += &format!(
                "\n- `{} {}` uses `{}`.",
                route["method"].as_str().unwrap_or(""),
                route["path"].as_str().unwrap_or(""),
                route["pipeline"].as_str().unwrap_or("")
            );
        }
    }
    Ok(
        json!({"program":program,"operation":name,"active":active,"components":pages,"service":api,"markdown":md}),
    )
}

pub(super) fn impact(home: &Home, p: &Program) -> Result<Value, String> {
    let dir = paths::confined_join(&home.root, Path::new("factory"))?;
    let mut consumers = json!({});
    for k in &p.pipelines {
        consumers[k] = json!([]);
    }
    for name in records(&dir, "programs")? {
        let Ok((other, _)) = Program::load(home, &name) else {
            continue;
        };
        for k in other.pipelines {
            if let Some(list) = consumers[&k].as_array_mut() {
                list.push(json!({"program":name,"environment":other.environment}));
            }
        }
    }
    Ok(consumers)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn suspension_preserves_recovery_but_blocks_writes() {
        let dir = tempfile::tempdir().unwrap();
        for state in ["suspended", "retired"] {
            save(
                &file(dir.path(), "lifecycle", "app").unwrap(),
                &json!({"state":state}),
            )
            .unwrap();
            for op in [
                None,
                Some("request"),
                Some("service-start"),
                Some("service-restore"),
            ] {
                assert!(admits(dir.path(), "app", op).is_err());
            }
            assert!(admits(dir.path(), "app", Some("service-verify")).is_ok());
        }
    }
}
