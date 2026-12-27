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

pub(super) const BACKENDS: [&str; 4] = ["docker", "openshell", "gvisor", "kata"];

fn distribution(mut values: Vec<u64>) -> Value {
    if values.is_empty() {
        return Value::Null;
    }
    values.sort_unstable();
    let n = values.len();
    json!({"samples":n,"mean":values.iter().map(|&v|v as u128).sum::<u128>()/ n as u128,"p95":values[(95*n).div_ceil(100)-1]})
}

fn compare(rows: &[Value]) -> Value {
    let mut groups = json!({});
    for key in BACKENDS {
        let subset: Vec<_> = rows.iter().filter(|row| row["backend"] == key).collect();
        if subset.is_empty() {
            continue;
        }
        let mut duration = Vec::new();
        let mut cpu = Vec::new();
        let mut memory = Vec::new();
        for row in &subset {
            if let (Some(start), Some(end)) =
                (row["started_ms"].as_u64(), row["finished_ms"].as_u64())
            {
                duration.extend(end.checked_sub(start));
            }
            if let Some(samples) = row["resource_samples"].as_array() {
                for sample in samples {
                    cpu.extend(sample["cpu_usec"].as_u64());
                    memory.extend(sample["memory_peak_bytes"].as_u64());
                }
            }
        }
        groups[key] = json!({"jobs":subset.len(),
            "verified_clear":subset.iter().filter(|row|row["status"]=="completed" && row["verified"]==true && row["cleanup"]=="clear").count(),
            "execution_ms":distribution(duration),"cpu_usec":distribution(cpu),"memory_peak_bytes":distribution(memory)});
    }
    groups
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
        let retried = row["provision_retries"] == 1
            || row["resume_count"].as_u64().unwrap_or(0) > 0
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
    json!({"runtimes":compare(rows),"window":rows.len(),"terminal":terminal,"verified_clear":verified,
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
    fn compare_only_known_backends_and_real_samples() {
        let report = summarize(&[
            json!({"backend":"docker","status":"completed","verified":true,"cleanup":"clear","resource_samples":[{"cpu_usec":100,"memory_peak_bytes":80}],"started_ms":1,"finished_ms":50}),
            json!({"backend":"docker","status":"failed","resource_samples":[{"cpu_usec":200,"memory_peak_bytes":160}]}),
            json!({"backend":"openshell","status":"running"}),
            json!({"backend":"private-key","name":"private-key"}),
        ]);
        assert_eq!(report["runtimes"]["docker"]["cpu_usec"]["mean"], 150);
        assert_eq!(
            report["runtimes"]["docker"]["memory_peak_bytes"]["p95"],
            160
        );
        assert_eq!(report["runtimes"]["docker"]["execution_ms"]["samples"], 1);
        assert_eq!(report["runtimes"]["docker"]["verified_clear"], 1);
        assert!(report["runtimes"]["openshell"]["cpu_usec"].is_null());
        assert!(!report.to_string().contains("private-key"));
    }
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
