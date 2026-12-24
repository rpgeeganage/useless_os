use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Report {
    pub verified_jobs: u32,
    pub autonomous: Option<f64>,
    pub saved_minutes: Option<i64>,
    pub status: String,
}

pub fn measure(
    verified: u32,
    baseline_minutes: Option<u32>,
    review: u32,
    recovery: u32,
    helped: u32,
    coverage_complete: bool,
    retries_deduped: bool,
) -> Report {
    measure_jobs(Jobs {
        verified,
        baseline_minutes,
        review,
        recovery,
        helped,
        coverage_complete,
        retries_deduped,
        raw_attempts: verified,
    })
}

pub struct Jobs {
    pub verified: u32,
    pub baseline_minutes: Option<u32>,
    pub review: u32,
    pub recovery: u32,
    pub helped: u32,
    pub coverage_complete: bool,
    pub retries_deduped: bool,
    pub raw_attempts: u32,
}

pub fn measure_jobs(jobs: Jobs) -> Report {
    let Jobs {
        verified,
        baseline_minutes,
        review,
        recovery,
        helped,
        coverage_complete,
        retries_deduped,
        raw_attempts,
    } = jobs;
    let verified = if retries_deduped {
        verified
    } else {
        raw_attempts
    };
    if verified == 0 {
        return Report {
            verified_jobs: 0,
            autonomous: None,
            saved_minutes: baseline_minutes.map(|base| {
                let _ = base;
                -((review + recovery) as i64)
            }),
            status: if baseline_minutes.is_none() {
                "unmeasured"
            } else {
                "ok"
            }
            .into(),
        };
    }
    let Some(base) = baseline_minutes else {
        return Report {
            verified_jobs: verified,
            autonomous: None,
            saved_minutes: None,
            status: "unmeasured".into(),
        };
    };
    let saved = (verified * base) as i64 - review as i64 - recovery as i64;
    let autonomous = if coverage_complete {
        Some((verified - helped) as f64 / verified as f64)
    } else {
        None
    };
    Report {
        verified_jobs: verified,
        autonomous,
        saved_minutes: Some(saved),
        status: if coverage_complete {
            "ok"
        } else {
            "unknown_coverage"
        }
        .into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f25_savings_and_autonomy() {
        let report = measure(3, Some(10), 6, 5, 1, true, true);
        assert_eq!(report.saved_minutes, Some(19));
        assert_eq!(report.autonomous, Some(2.0 / 3.0));
        assert_eq!(measure(3, None, 0, 0, 0, true, true).status, "unmeasured");
        assert!(measure(3, Some(10), 6, 5, 1, false, true)
            .autonomous
            .is_none());
        assert_eq!(measure(0, Some(10), 0, 0, 0, true, true).verified_jobs, 0);
        assert!(
            measure(1, Some(1), 5, 5, 0, true, true)
                .saved_minutes
                .unwrap()
                < 0
        );
        let deduped = measure_jobs(Jobs {
            verified: 3,
            baseline_minutes: Some(10),
            review: 6,
            recovery: 5,
            helped: 1,
            coverage_complete: true,
            retries_deduped: true,
            raw_attempts: 5,
        });
        let inflated = measure_jobs(Jobs {
            verified: 3,
            baseline_minutes: Some(10),
            review: 6,
            recovery: 5,
            helped: 1,
            coverage_complete: true,
            retries_deduped: false,
            raw_attempts: 5,
        });
        assert_eq!(deduped.verified_jobs, 3);
        assert_eq!(inflated.verified_jobs, 5);
    }
}
