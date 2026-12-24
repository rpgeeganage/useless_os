use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct JobGap {
    pub job_id: String,
    pub missing: Vec<String>,
    pub denied: bool,
    pub unknown: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Rank {
    pub candidate: String,
    pub candidate_jobs: Vec<String>,
    pub still_blocked: Vec<String>,
    pub unknown: Vec<String>,
}

pub fn rank(jobs: &[JobGap], candidate: &[&str]) -> Rank {
    let added: BTreeSet<_> = candidate.iter().copied().collect();
    let mut unlocked = Vec::new();
    let mut blocked = Vec::new();
    let mut unknown = Vec::new();
    for job in jobs {
        if job.denied {
            continue;
        }
        if job.unknown {
            unknown.push(job.job_id.clone());
            continue;
        }
        if job.missing.iter().all(|need| added.contains(need.as_str())) {
            unlocked.push(job.job_id.clone());
        } else {
            blocked.push(job.job_id.clone());
        }
    }
    Rank {
        candidate: candidate.join("+"),
        candidate_jobs: unlocked,
        still_blocked: blocked,
        unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f23_camera_unlocks_two_and_denied_is_ignored() {
        let jobs = vec![
            JobGap {
                job_id: "a".into(),
                missing: vec!["camera".into()],
                denied: false,
                unknown: false,
            },
            JobGap {
                job_id: "b".into(),
                missing: vec!["camera".into()],
                denied: false,
                unknown: false,
            },
            JobGap {
                job_id: "c".into(),
                missing: vec!["camera".into(), "ram".into()],
                denied: false,
                unknown: false,
            },
            JobGap {
                job_id: "d".into(),
                missing: vec!["storage".into()],
                denied: false,
                unknown: false,
            },
            JobGap {
                job_id: "e".into(),
                missing: vec!["camera".into()],
                denied: true,
                unknown: false,
            },
        ];
        assert_eq!(rank(&jobs, &["camera"]).candidate_jobs.len(), 2);
        assert_eq!(rank(&jobs, &["camera", "ram"]).candidate_jobs.len(), 3);
        assert!(!rank(&jobs, &["camera"])
            .candidate_jobs
            .iter()
            .any(|id| id == "e"));
    }
}
