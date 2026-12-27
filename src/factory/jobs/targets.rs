//! Caller-private minute samples. A missing minute is never a healthy minute.
use super::*;
use std::collections::BTreeMap;
const MINUTE: u64 = 60_000;
const KEEP: u64 = 1440;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    #[serde(default)]
    targets: BTreeMap<String, Rule>,
    #[serde(default)]
    history: Vec<String>,
    minutes: Option<u64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Rule {
    min: Option<u64>,
    max: Option<u64>,
    minutes: u64,
    pass_percent: u64,
}

fn evaluate(query: Query, history: &BTreeMap<u64, Value>, minute: u64) -> Result<Value, String> {
    let count = query.minutes.unwrap_or(60);
    if !(1..=KEEP).contains(&count) || query.history.len() > 8 || query.targets.len() > 16 {
        return Err("invalid_window".into());
    }
    let current = history.get(&minute).ok_or("sample_unavailable")?;
    let mut targets = json!({});
    let mut series = json!({});
    let mut ready = true;
    for key in query.history.iter().chain(query.targets.keys()) {
        if !current[key].is_u64() {
            return Err("unknown_gauge".into());
        }
    }
    let sample = |key: &str, n: u64| {
        (0..n)
            .rev()
            .map(|offset| {
                minute
                    .checked_sub(offset)
                    .and_then(|m| history.get(&m))
                    .and_then(|row| row[key].as_u64())
            })
            .collect::<Vec<_>>()
    };
    for key in query.history {
        series[&key] = json!(sample(&key, count));
    }
    for (key, r) in query.targets {
        if r.min.is_some() == r.max.is_some()
            || !(1..=100).contains(&r.pass_percent)
            || !(1..=KEEP).contains(&r.minutes)
        {
            return Err("invalid_target".into());
        }
        let rows = sample(&key, r.minutes);
        let missing = rows.iter().filter(|n| n.is_none()).count();
        let passing = rows
            .into_iter()
            .flatten()
            .filter(|n| r.max.is_none_or(|m| *n <= m) && r.min.is_none_or(|m| *n >= m))
            .count() as u64;
        let status = if missing > 0 {
            "insufficient"
        } else if passing * 100 >= r.minutes * r.pass_percent {
            "met"
        } else {
            "breached"
        };
        ready &= status == "met";
        targets[&key] =
            json!({"minutes":r.minutes,"passing":passing,"missing":missing,"status":status});
    }
    Ok(json!({"ready":ready,"minute":minute,"minutes":count,"history":series,"targets":targets}))
}

pub(super) fn sample(dir: &Path, text: Option<&str>) -> Result<Value, String> {
    let path = paths::confined_join(dir, Path::new("metric-history.json"))?;
    let _guard = lease(&path.with_extension("lock"))?.ok_or("factory_busy")?;
    let minute = now() / MINUTE;
    if text.is_none()
        && path
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .is_some_and(|t| t.as_secs() / 60 == minute)
    {
        return Ok(Value::Null);
    }
    let mut history: BTreeMap<u64, Value> = if path.try_exists().map_err(error)? {
        serde_json::from_slice(&fs::read(&path).map_err(error)?).map_err(|_| "invalid_history")?
    } else {
        BTreeMap::new()
    };
    if history.last_key_value().is_some_and(|(&m, _)| m > minute) {
        return Err("clock_changed".into());
    }
    let metrics = metrics::extract(&dir.join("jobs"), dir)?;
    history.retain(|&m, _| minute - m < KEEP);
    history.insert(minute, metrics["gauges"].clone());
    let result = match text {
        Some(t) => evaluate(
            serde_json::from_str(t).map_err(|_| "invalid_targets")?,
            &history,
            minute,
        )?,
        None => Value::Null,
    };
    crate::state::write_private(&path, &serde_json::to_string(&history).map_err(error)?)
        .map_err(error)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_minutes_and_thresholds_are_distinct() {
        let mut h = BTreeMap::from([(4, json!({"errors":1})), (6, json!({"errors":0}))]);
        let q = || {
            serde_json::from_value(json!({"targets":{"errors":{"minutes":3,"passPercent":66,"max":0}},"minutes":3,"history":["errors"]})).unwrap()
        };
        let a = evaluate(q(), &h, 6).unwrap();
        assert_eq!(a["targets"]["errors"]["status"], "insufficient");
        assert_eq!(a["history"]["errors"], json!([1, null, 0]));
        h.insert(5, json!({"errors":0}));
        assert_eq!(evaluate(q(), &h, 6).unwrap()["ready"], true);
        h.insert(5, json!({"errors":1}));
        assert_eq!(
            evaluate(q(), &h, 6).unwrap()["targets"]["errors"]["status"],
            "breached"
        );
    }
}
