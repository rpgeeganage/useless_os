//! Device observations and effects available to embedded workflows.
use super::*;

const MAX_ARCHIVE: u64 = 24 * 1024 * 1024;

fn text<'v>(value: &'v Value, key: &str) -> Result<&'v str, String> {
    value[key].as_str().ok_or_else(|| UNAVAILABLE.into())
}

fn hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl Scope<'_> {
    fn remote_path(&self) -> String {
        format!(
            "factory/native-remote/{}/{}.json",
            self.workflow.name, self.reference
        )
    }

    fn sealed_dir(&self) -> String {
        format!(
            "factory/native-sealed/{}/{}",
            self.workflow.name, self.reference
        )
    }

    fn sealed(&self) -> Result<Value, String> {
        let folder = self.sealed_dir();
        let path = paths::confined_join(&self.home.root, Path::new(&folder))?;
        let mut held = Map::new();
        for entry in fs::read_dir(path).into_iter().flatten().flatten().take(128) {
            let file = entry.file_name().to_string_lossy().into_owned();
            if let Some(name) = file.strip_suffix(".json") {
                held.insert(
                    name.into(),
                    read_json(&self.home.root, &format!("{folder}/{file}"))?,
                );
            }
        }
        Ok(Value::Object(held))
    }

    fn remote(&self) -> Result<Value, String> {
        read_json(&self.home.root, &self.remote_path())
    }

    fn device(&self, action: &str, target: &str, body: &str) -> Result<Value, String> {
        super::super::controller::guard(self.home, self.bundle, action)?;
        super::super::execute(self.home, self.bundle, self.dir, action, Some(target), body)
    }

    fn archive(&self, revision: &str) -> Result<Option<Vec<u8>>, String> {
        if !hex(revision, 40) {
            return Err(UNAVAILABLE.into());
        }
        let relative = format!(
            "factory/native-remote/{}/{}/{revision}.tar.gz",
            self.workflow.name, self.reference
        );
        private_read(&self.home.root, &relative, MAX_ARCHIVE)
    }

    /// Approved recorded archives for the requested pull request only.
    pub(super) fn files(
        &self,
        op: &str,
        input: &Map<String, Value>,
    ) -> Result<Vec<(String, Vec<u8>)>, String> {
        let mut files = Vec::new();
        if self.workflow.name != "pr-check" || op != "check" {
            return Ok(files);
        }
        let Some(number) = input.get("number").and_then(Value::as_u64) else {
            return Ok(files);
        };
        let remote = self.remote()?;
        let pull = &remote["pulls"][number.to_string()];
        for side in ["base", "head"] {
            let Some(revision) = pull[side]["sha"].as_str() else {
                continue;
            };
            if !self.record.data["archives"][revision].is_string() || !hex(revision, 40) {
                continue;
            }
            if let Some(bytes) = self.archive(revision)? {
                files.push((format!("archives/{revision}"), bytes));
            }
        }
        Ok(files)
    }

    fn check_view(&self, job: &str, entry: &Value) -> Value {
        if entry["caller"] != self.caller.as_str() {
            return json!({"state": "other_caller"});
        }
        let request = entry["request"].to_string();
        let Ok(status) = self.device("factory.status", job, &request) else {
            return json!({"state": "unavailable"});
        };
        if status["request_matches"] != true {
            return json!({"state": "unavailable"});
        }
        if matches!(status["status"].as_str(), Some("queued" | "running")) {
            return json!({"state": "pending"});
        }
        let binding = &entry["binding"];
        let ask = json!({"receipt": {"version": entry["request"]["version"],
            "base": binding["base"], "head": binding["head"]}});
        match self.device("factory.status", job, &ask.to_string()) {
            Ok(view) => json!({"state": view["outcome"], "cleanup": view["cleanup"]}),
            Err(_) => json!({"state": "unavailable"}),
        }
    }

    pub(super) fn observe(
        &self,
        _op: &str,
        input: &Map<String, Value>,
        state: &Value,
    ) -> Result<Value, String> {
        match self.workflow.name {
            "pr-check" => {
                let mut jobs = Map::new();
                for (job, entry) in state["checks"].as_object().into_iter().flatten() {
                    jobs.insert(job.clone(), self.check_view(job, entry));
                }
                Ok(json!({"remote": self.remote()?, "jobs": jobs}))
            }
            "issue-proposal" => {
                let program = text(&self.record.data, "program")?;
                let info = self
                    .device("factory.negotiate", program, "")
                    .unwrap_or(Value::Null);
                let catalog =
                    super::super::workflow::discover(self.home, self.bundle).unwrap_or(Value::Null);
                let mut pipelines = Map::new();
                for name in info["pipelines"]
                    .as_object()
                    .into_iter()
                    .flatten()
                    .map(|(k, _)| k)
                {
                    let source = &catalog["pipelines"][name];
                    pipelines.insert(name.clone(), json!({"github": source["github"],
                        "requirements": source["requirements"], "workflow_sha256": source["workflow_sha256"]}));
                }
                let mut progress = Map::new();
                for (key, entry) in state["objectives"].as_object().into_iter().flatten() {
                    if entry["caller"] == self.caller.as_str() {
                        if let Ok(seen) = self.device("factory.progress", key, "") {
                            if seen["program"] == program {
                                progress.insert(key.clone(), seen["status"].clone());
                            }
                        }
                    }
                }
                Ok(
                    json!({"remote": self.remote()?, "program": info, "pipelines": pipelines, "progress": progress}),
                )
            }
            "dependency-proposal" => {
                let runtime = fs::read(self.home.root.join("factory/runtime.json"))
                    .ok()
                    .and_then(|raw| serde_json::from_slice::<Value>(&raw).ok())
                    .unwrap_or(Value::Null);
                let wheels = runtime.get("wheels").cloned().unwrap_or(json!({}));
                let audited = wheels.as_object().is_some_and(|map| {
                    map.values().all(|digest| {
                        digest.as_str().is_some_and(|d| {
                            hex(d, 64)
                                && paths::confined_join(
                                    &self.home.root,
                                    Path::new(&format!("factory/wheels/{d}.whl")),
                                )
                                .ok()
                                .filter(|p| {
                                    fs::symlink_metadata(p)
                                        .is_ok_and(|m| m.is_file() && m.len() <= 40 << 20)
                                })
                                .and_then(|p| fs::read(p).ok())
                                .is_some_and(|bytes| evidence::hash(&bytes) == d)
                        })
                    })
                });
                Ok(json!({"remote": self.remote()?, "wheels": wheels, "audited": audited}))
            }
            "review-eligibility" => {
                let data = &self.record.data;
                let objective = input
                    .get("objective")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let operation = if objective == data["objective"].as_str().unwrap_or_default()
                    && !objective.is_empty()
                {
                    self.device("factory.progress", objective, "")
                        .unwrap_or(Value::Null)
                } else {
                    Value::Null
                };
                let binding = &data["binding"];
                let (base, head) = (text(binding, "base")?, text(binding, "head")?);
                if !hex(base, 40) || !hex(head, 40) {
                    return Err(UNAVAILABLE.into());
                }
                let job = format!(
                    "pr-{}-{}-{}-{}",
                    binding["repo_id"],
                    binding["number"],
                    &base[..8],
                    &head[..8]
                );
                let policy = &data["policy"];
                let receipt = verification::policy_receipt(
                    self.home,
                    &job,
                    text(policy, "version")?,
                    base,
                    head,
                    text(policy, "verifier_key")?,
                );
                Ok(
                    json!({"remote": self.remote()?, "operation": {"name": operation["name"], "program": operation["program"], "action": operation["action"]},
                    "receipt": receipt, "job": job}),
                )
            }
            "study" => Ok(json!({"remote": self.remote()?, "sealed": self.sealed()?})),
            "host-evidence" => {
                let runtime = crate::factory::managed::profile(self.home)
                    .map(|(_, id)| id)
                    .ok();
                Ok(json!({"runtime": runtime}))
            }
            _ => Ok(json!({})),
        }
    }

    pub(super) fn apply(&self, effect: &Value) -> Result<(), String> {
        match effect["kind"].as_str() {
            Some("activate_check") => self.activate(&effect["spec"], &effect["expires"]),
            Some("withdraw_check") => {
                verification::withdraw(self.home, text(effect, "id")?, &self.owner())
            }
            Some("submit_check") => self.submit_check(effect),
            Some("record_check") => self.record_check(effect),
            Some("seal") => {
                let name = name_of(effect["name"].as_str())?;
                let relative = format!("{}/{name}.json", self.sealed_dir());
                match read_json(&self.home.root, &relative)? {
                    Value::Null => save(
                        &paths::confined_join(&self.home.root, Path::new(&relative))?,
                        &effect["value"],
                    ),
                    held if held == effect["value"] => Ok(()),
                    _ => Err("sealed_conflict".into()),
                }
            }
            Some("simulate_objective") => {
                let request = &effect["request"];
                let program = text(request, "program")?;
                if self.record.data["program"] != program || request["deploy"] != false {
                    return Err(UNAVAILABLE.into());
                }
                let plan = self.device("factory.negotiate", program, &request.to_string())?;
                if plan["simulation"] != true
                    || plan["ready"] != true
                    || plan["plan"]["delivery"] != false
                {
                    return Err("objective_blocked".into());
                }
                Ok(())
            }
            _ => Err(UNAVAILABLE.into()),
        }
    }

    fn activate(&self, spec: &Value, expires: &Value) -> Result<(), String> {
        let lease = json!({"record": self.digest, "policy": self.bundle.policy_hash,
            "expires": expires});
        verification::activate(self.home, spec, &self.owner(), &lease)
    }

    fn current_pull(&self, remote: &Value, binding: &Value) -> Result<(), String> {
        let number = binding["number"].as_u64().ok_or(UNAVAILABLE)?;
        let pull = &remote["pulls"][number.to_string()];
        if remote["installation"] != binding["installation_id"]
            || pull["state"] != "open"
            || pull["base"]["sha"] != binding["base"]
            || pull["head"]["sha"] != binding["head"]
            || pull["base"]["ref"] != binding["base_ref"]
            || pull["head"]["repo"]["id"] != binding["repo_id"]
            || pull["base"]["repo"]["id"] != binding["repo_id"]
        {
            return Err("stale_revision".into());
        }
        Ok(())
    }

    fn submit_check(&self, effect: &Value) -> Result<(), String> {
        let job = name_of(effect["job"].as_str())?;
        let binding = &effect["binding"];
        let spec = &effect["spec"];
        let request = json!({"verification": spec["id"], "version": spec["version"],
            "isolation": "container"})
        .to_string();
        self.current_pull(&self.remote()?, binding)?;
        let journal_rel = format!("native-checks/{job}.json");
        let journal = json!({"binding": binding, "request": request});
        let saved = read_json(self.dir, &journal_rel)?;
        if !saved.is_null() && saved != journal {
            return Err("job_name_conflict".into());
        }
        if !saved.is_null() {
            if let Ok(status) = self.device("factory.status", job, &request) {
                return if status["request_matches"] == true {
                    Ok(())
                } else {
                    Err("job_name_conflict".into())
                };
            }
            if self.dir.join(format!("jobs/{job}.json")).exists() {
                return Err("job_name_conflict".into());
            }
        }
        for side in ["base", "head"] {
            let pin = &spec[side];
            let (alias, revision, digest) = (
                text(pin, "repo")?,
                text(pin, "revision")?,
                text(pin, "archive_sha256")?,
            );
            name_of(Some(alias))?;
            if self.record.data["archives"][revision] != digest {
                return Err(UNAVAILABLE.into());
            }
            let bytes = self.archive(revision)?.ok_or(UNAVAILABLE)?;
            if evidence::hash(&bytes) != digest {
                return Err(UNAVAILABLE.into());
            }
            let relative = format!("factory/sources/{alias}/{revision}.tar.gz");
            match private_read(&self.home.root, &relative, MAX_ARCHIVE)? {
                Some(existing) if existing != bytes => return Err("check_conflict".into()),
                Some(_) => {}
                None => {
                    let path = paths::confined_join(&self.home.root, Path::new(&relative))?;
                    crate::state::write_atomic_bytes(&path, &bytes).map_err(|_| UNAVAILABLE)?;
                }
            }
        }
        let expires = json!(now() / 1000 + 7 * 86400);
        self.activate(spec, &expires)?;
        let ready = self.device("factory.onboard", "private-check", &request)?;
        if ready["ready"] != true {
            return Err("verification_unavailable".into());
        }
        self.current_pull(&self.remote()?, binding)?;
        save(
            &paths::confined_join(self.dir, Path::new(&journal_rel))?,
            &journal,
        )?;
        self.device("factory.submit", job, &request)?;
        Ok(())
    }

    fn record_check(&self, effect: &Value) -> Result<(), String> {
        let mut remote = self.remote()?;
        self.current_pull(&remote, &effect["binding"])?;
        let body = &effect["check"];
        let identity = text(body, "external_id")?;
        if remote["checks"].is_null() {
            remote["checks"] = json!({});
        }
        let checks = remote["checks"].as_object_mut().ok_or(UNAVAILABLE)?;
        let found = checks
            .get(identity)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        match found.as_slice() {
            [] => {}
            [one] if one == body => return Ok(()),
            [one] if one["status"] == "pending" && body["status"] == "completed" => {}
            _ => return Err("contradictory_remote".into()),
        }
        checks.insert(identity.into(), json!([body]));
        let path = paths::confined_join(&self.home.root, Path::new(&self.remote_path()))?;
        save(&path, &remote)
    }
}
