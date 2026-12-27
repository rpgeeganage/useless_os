//! Aggregate the same bounded, permission-filtered window returned to this caller.
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn timing(mut sample: Vec<u64>) -> Value {
    if sample.is_empty() {
        return Value::Null;
    }
    sample.sort_unstable();
    let n = sample.len();
    json!({"samples":n,"mean_ms":sample.iter().map(|&v|v as u128).sum::<u128>() / n as u128,
        "p95_ms":sample[(95*n).div_ceil(100)-1]})
}

pub(super) fn summarize(rows: &[Value]) -> Value {
    let mut stages = BTreeMap::<&str, usize>::new();
    let (mut verified, mut terminal, mut recovered, mut retries, mut cleanup, mut exports) =
        (0, 0, 0, 0, 0, 0);
    let (mut cost, mut priced, mut unpriced) = (0u64, 0, 0);
    let (mut waits, mut times) = (Vec::new(), Vec::new());
    for row in rows {
        let elapsed = |a: &str, b: &str| row[b].as_u64()?.checked_sub(row[a].as_u64()?);
        waits.extend(elapsed("submitted_ms", "started_ms"));
        times.extend(elapsed("started_ms", "finished_ms"));
        if matches!(row["cleanup"].as_str(), Some("unknown" | "pending")) {
            cleanup += 1;
        }
        if matches!(
            row["telemetry"].as_str(),
            Some("partial" | "failed" | "queued")
        ) {
            exports += 1;
        }
        if let Some(n) = row["estimated_cost_micros"].as_u64() {
            cost = cost.saturating_add(n);
            priced += 1;
        } else if row["agent_calls"].as_u64().unwrap_or(0) > 0 {
            unpriced += 1;
        }
        if matches!(row["status"].as_str(), Some("queued" | "running")) {
            continue;
        }
        terminal += 1;
        let retried = row["resume_count"].as_u64().unwrap_or(0) > 0
            || row["attempt"].as_u64().unwrap_or(0) > 1;
        if retried {
            retries += 1;
        }
        if row["status"] == "completed" && row["verified"] == true && row["cleanup"] == "clear" {
            verified += 1;
            if retried {
                recovered += 1;
            }
        }
        if matches!(row["status"].as_str(), Some("failed" | "interrupted")) {
            *stages
                .entry(row["stage"].as_str().unwrap_or("unknown"))
                .or_default() += 1;
        }
    }
    json!({"window":rows.len(),"terminal":terminal,"verified_clear":verified,
        "verified_percent":(terminal>0).then(||100*verified/terminal),
        "retried":retries,"recovered":recovered,"failure_stages":stages,
        "queue":timing(waits),"execution":timing(times),"cleanup_pending":cleanup,
        "export_attention":exports,"estimated_cost_micros":(priced>0).then_some(cost),
        "priced_jobs":priced,"unpriced_agent_jobs":unpriced})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts_only_verified_clean_results_and_observed_costs() {
        let report = summarize(&[
            json!({"status":"running","started_ms":50,"submitted_ms":10,"agent_calls":1}),
            json!({"status":"completed","started_ms":10,"finished_ms":60,"verified":true,"cleanup":"clear","attempt":2,"estimated_cost_micros":4}),
            json!({"status":"failed","stage":"test","cleanup":"pending","started_ms":70,"finished_ms":60,"name":"private"}),
        ]);
        assert_eq!(report["verified_percent"], 50);
        assert_eq!(report["recovered"], 1);
        assert_eq!(report["execution"]["p95_ms"], 50);
        assert_eq!(report["queue"]["mean_ms"], 40);
        assert_eq!(report["failure_stages"]["test"], 1);
        assert_eq!(report["unpriced_agent_jobs"], 1);
        assert!(!report.to_string().contains("private"));
        assert!(summarize(&[])["verified_percent"].is_null());
    }
}
