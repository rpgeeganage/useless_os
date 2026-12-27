//! Conservative caller/program reservations. Keep uncertain work charged across
//! restarts. An invocation or rollback never consumes the development allowance.
use super::*;
const DAY: u64 = 86_400_000;

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Limits {
    max_cpus: Option<u64>,
    max_memory_mib: Option<u64>,
    max_workspace_mib: Option<u64>,
    min_free_mib: Option<u64>,
    max_snapshot_mib: Option<u64>,
    pub(super) snapshot_retention_days: Option<u64>,
    timeout_seconds: Option<u64>,
    daily_objectives: Option<u64>,
    daily_calls: Option<u64>,
    daily_cost_micros: Option<u64>,
}

impl Limits {
    pub(super) fn valid(&self) -> bool {
        self.daily_objectives.is_none_or(|n| n <= 4096)
            && self
                .timeout_seconds
                .is_none_or(|n| (1..=86400).contains(&n))
            && self.max_snapshot_mib.is_none_or(|n| n <= 1048576)
            && self
                .snapshot_retention_days
                .is_none_or(|n| (1..=3650).contains(&n))
    }

    pub(super) fn check(&self, home: &Home) -> Result<(), String> {
        if self
            .min_free_mib
            .is_some_and(|n| crate::capacity::current(home).disk_free_bytes / 1048576 < n)
        {
            return Err("storage_budget_exhausted".into());
        }
        if self.max_cpus.is_some()
            || self.max_memory_mib.is_some()
            || self.max_workspace_mib.is_some()
        {
            // The Docker-compatible profile also verifies the effective limits
            // on inspection. Never assume a gateway enforces those ceilings.
            if managed::backend(home)? == managed::Backend::Openshell
                || self.max_cpus.is_some_and(|v| v < 1)
                || self.max_memory_mib.is_some_and(|v| v < 512)
                || self.max_workspace_mib.is_some_and(|v| v < 128)
            {
                return Err("resource_limit".into());
            }
        }
        Ok(())
    }

    pub(super) fn preview(
        &self,
        dir: &Path,
        program: &str,
        estimate: &Value,
    ) -> Result<(), String> {
        if self.daily_calls.is_none()
            && self.daily_cost_micros.is_none()
            && self.daily_objectives.is_none()
        {
            return Ok(());
        }
        let ledger = read(&file(dir, "budgets", program)?)?;
        let day = now() / DAY;
        let calls = estimate["calls"].as_u64().ok_or("invalid_budget")?;
        let price = estimate["cost_micros"].as_u64();
        if calls > 0 && price.is_none() && self.daily_cost_micros.is_some() {
            return Err("unpriced_agent".into());
        }
        // Empty names are invalid for submitted work. This exercises the same
        // reservation without modifying the ledger or reusing a previous debit.
        self.debit(&ledger, day, "", calls, price.unwrap_or_default())
            .map(|_| ())
    }

    fn debit(
        &self,
        prior: &Value,
        day: u64,
        name: &str,
        calls: u64,
        cost: u64,
    ) -> Result<Value, String> {
        if prior["day"].as_u64().is_some_and(|v| v > day) {
            return Err("clock_changed".into());
        }
        if prior["day"] == day
            && prior["unpriced_calls"].as_u64().unwrap_or_default() > 0
            && self.daily_cost_micros.is_some()
        {
            return Err("unpriced_agent".into());
        }
        let mut ledger = if prior["day"] == day {
            prior.clone()
        } else {
            json!({"day":day,"objectives":0,"calls":0,"cost_micros":0,"reservations":{}})
        };
        if !ledger["reservations"][name].is_null() {
            return Ok(ledger);
        }
        for (key, add, limit) in [
            ("objectives", 1, self.daily_objectives.or(Some(4096))),
            ("calls", calls, self.daily_calls),
            ("cost_micros", cost, self.daily_cost_micros),
        ] {
            let n = ledger[key]
                .as_u64()
                .ok_or("invalid_budget")?
                .checked_add(add)
                .ok_or("program_budget_exhausted")?;
            if limit.is_some_and(|cap| n > cap) {
                return Err("program_budget_exhausted".into());
            }
            ledger[key] = json!(n);
        }
        ledger["reservations"][name] = json!(true);
        Ok(ledger)
    }
}

impl Operation<'_> {
    pub(super) fn deadline(&self) -> Option<u64> {
        let caller = self
            .request
            .constraints
            .as_ref()
            .and_then(|v| v.max_seconds);
        self.program
            .limits
            .timeout_seconds
            .into_iter()
            .chain(caller)
            .min()
            .map(|n| {
                self.state["submitted_ms"]
                    .as_u64()
                    .unwrap_or_default()
                    .saturating_add(n.saturating_mul(1000))
            })
    }
    pub(super) fn reserve(&mut self) -> Result<(), String> {
        let limits = &self.program.limits;
        if !self.state["budget"].is_null()
            || (limits.daily_calls.is_none()
                && limits.daily_cost_micros.is_none()
                && limits.daily_objectives.is_none())
        {
            return Ok(());
        }
        let (mut calls, mut cost, mut unpriced) = (0u64, 0u64, 0u64);
        for key in &self.program.pipelines {
            let (spec, _, _) = workflow::definition(self.home, key)?;
            let (n, price) = spec.reservation();
            calls += n;
            if n > 0 && limits.daily_cost_micros.is_some() && price.is_none() {
                return Err("unpriced_agent".into());
            }
            if price.is_none() {
                unpriced += n;
            }
            cost += n * price.unwrap_or_default() as u64;
        }
        let path = file(self.dir, "budgets", &self.request.program)?;
        let _guard = lease(&path.with_extension("lock"))?.ok_or("factory_busy")?;
        let prior = read(&path)?;
        let day = now() / DAY;
        let mut ledger = limits.debit(
            &prior,
            day,
            self.state["name"].as_str().ok_or("invalid_operation")?,
            calls,
            cost,
        )?;
        if prior["day"] != day
            || prior["reservations"][self.state["name"].as_str().ok_or("invalid_operation")?]
                .is_null()
        {
            ledger["unpriced_calls"] =
                json!(ledger["unpriced_calls"].as_u64().unwrap_or_default() + unpriced);
        }
        save(&path, &ledger)?;
        self.state["budget"] = json!({"day":day,"reserved_calls":calls,"unpriced_calls":unpriced,"reserved_cost_micros":cost,"daily":summary(ledger)});
        save(self.path, &self.state)
    }
}

pub(super) fn summary(mut v: Value) -> Value {
    if let Some(m) = v.as_object_mut() {
        m.remove("reservations");
    }
    v
}
pub(in crate::factory) fn snapshot_cap(home: &Home, program: &str) -> Result<Option<u64>, String> {
    Ok(Program::load(home, program)?
        .0
        .limits
        .max_snapshot_mib
        .map(|v| v * 1048576))
}

impl Context<'_> {
    pub(super) fn prune(&self, name: &str) -> Result<Value, String> {
        let (p, _) = Program::load(self.home, name)?;
        let home = p.isolation.scope(self.home);
        guard(&home, self.bundle, "factory.rollout")?;
        guard(&home, self.bundle, "factory.artifacts")?;
        let days = p
            .limits
            .snapshot_retention_days
            .ok_or("retention_disabled")?;
        let _guard = lease(&self.dir.join("admission.lock"))?.ok_or("factory_busy")?;
        for key in records(self.dir, "pending")? {
            if read(&file(self.dir, "operations", &key)?)?["program"] == name {
                return Err("factory_busy".into());
            }
        }
        let release = read(&file(self.dir, "releases", name)?)?;
        let mut keep = BTreeSet::new();
        for k in ["current", "candidate", "previous"] {
            for id in release[k].as_object().into_iter().flat_map(|m| m.values()) {
                let job = Job::inspect(&file(
                    self.dir,
                    "jobs",
                    id.as_str().ok_or("invalid_release")?,
                )?)?;
                let descriptor = evidence::verified(&home, &job)?.snapshot()?;
                if descriptor.is_null() {
                    continue;
                }
                for pin in [&job.report["source_sha256"], &descriptor["definition"]]
                    .into_iter()
                    .chain(descriptor["dependencies"].as_array().into_iter().flatten())
                {
                    keep.insert(pin.as_str().ok_or("invalid_snapshot")?.to_owned());
                }
            }
        }
        snapshots::prune(self.dir, name, days * DAY, &keep)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reservations_are_durable_bounded_and_idempotent() {
        let limits = Limits {
            daily_cost_micros: Some(10),
            daily_calls: Some(3),
            daily_objectives: Some(2),
            ..Default::default()
        };
        let l = limits.debit(&Value::Null, 1, "a", 2, 6).unwrap();
        assert_eq!(limits.debit(&l, 1, "a", 2, 6).unwrap(), l);
        assert!(limits.debit(&l, 1, "b", 1, 5).is_err());
        assert!(limits.debit(&l, 1, "b", 2, 4).is_err());
        let success = limits.debit(&l, 1, "b", 1, 4).unwrap();
        assert!(limits.debit(&success, 1, "c", 0, 0).is_err());
        assert!(limits.debit(&success, 2, "c", 3, 10).is_ok());
        assert!(summary(success)["reservations"].is_null());
    }
}
