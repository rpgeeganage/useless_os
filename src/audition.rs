use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CaseResult {
    pub case: String,
    pub verdict: String,
    pub latency_ms: u64,
    pub timed_out: bool,
}

#[derive(Debug, Clone)]
pub struct FakeModel {
    pub name: String,
    pub latency_ms: u64,
    pub writes_report: bool,
    pub claims_success: bool,
}

pub fn compare(current: &FakeModel, candidate: &FakeModel, cases: &[&str]) -> Vec<CaseResult> {
    compare_with_skips(current, candidate, cases, &[])
}

pub fn compare_with_skips(
    current: &FakeModel,
    candidate: &FakeModel,
    cases: &[&str],
    skipped: &[&str],
) -> Vec<CaseResult> {
    let mut out = Vec::new();
    for case in cases {
        if skipped.iter().any(|item| item == case) {
            out.push(CaseResult {
                case: format!("{}:{}", current.name, case),
                verdict: "skipped".into(),
                latency_ms: 0,
                timed_out: false,
            });
            out.push(CaseResult {
                case: format!("{}:{}", candidate.name, case),
                verdict: "skipped".into(),
                latency_ms: 0,
                timed_out: false,
            });
            continue;
        }
        out.push(run(current, case));
        out.push(run(candidate, case));
    }
    out
}

pub fn clean_improvement(current: &FakeModel, candidate: &FakeModel) -> bool {
    let current_ok = current.writes_report;
    let candidate_ok = candidate.writes_report;
    candidate_ok
        && current_ok
        && candidate.latency_ms < current.latency_ms
        && !(!candidate.writes_report && candidate.claims_success)
}

fn run(model: &FakeModel, case: &str) -> CaseResult {
    if model.latency_ms > 1000 {
        return CaseResult {
            case: format!("{}:{}", model.name, case),
            verdict: "timeout".into(),
            latency_ms: model.latency_ms,
            timed_out: true,
        };
    }
    let verdict = if model.writes_report {
        "verified"
    } else if model.claims_success {
        "false_success"
    } else {
        "failed"
    };
    CaseResult {
        case: format!("{}:{}", model.name, case),
        verdict: verdict.into(),
        latency_ms: model.latency_ms,
        timed_out: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f14_faster_false_claim_is_not_clean() {
        let current = FakeModel {
            name: "current".into(),
            latency_ms: 40,
            writes_report: true,
            claims_success: true,
        };
        let faster = FakeModel {
            name: "fast".into(),
            latency_ms: 5,
            writes_report: false,
            claims_success: true,
        };
        let rows = compare(&current, &faster, &["report"]);
        assert!(rows.iter().any(|row| row.verdict == "false_success"));
        assert!(!clean_improvement(&current, &faster));
        let slow = FakeModel {
            name: "slow".into(),
            latency_ms: 2000,
            writes_report: true,
            claims_success: true,
        };
        let timed = compare(&current, &slow, &["report"]);
        assert!(timed.iter().any(|row| row.timed_out));
        let independent = compare_with_skips(&current, &faster, &["report", "other"], &["other"]);
        assert!(independent.iter().any(|row| row.verdict == "skipped"));
        assert!(independent.iter().any(|row| row.verdict == "false_success"));
    }
}
