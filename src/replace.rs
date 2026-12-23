use crate::absence::{evaluate, teach, Kind, Sample, Verdict};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Example {
    pub samples: Vec<Sample>,
    pub expected: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Report {
    pub matched: usize,
    pub mismatches: usize,
    pub unsupported: usize,
    pub calls_avoided: usize,
    pub eligible: bool,
}

pub fn replay(examples: &[Example]) -> Result<Report, String> {
    let good = vec![
        Sample {
            seq: 1,
            run: 7,
            kind: Kind::Attached,
        },
        Sample {
            seq: 2,
            run: 7,
            kind: Kind::CopyVerified,
        },
        Sample {
            seq: 3,
            run: 7,
            kind: Kind::Detached,
        },
    ];
    let rule = teach(&good, 2)?;
    let mut matched = 0;
    let mut mismatches = 0;
    let mut unsupported = 0;
    for example in examples {
        let run = example.samples.first().map(|item| item.run).unwrap_or(0);
        let verdict = format!("{:?}", evaluate(&rule, run, &example.samples));
        if example.expected == "unsupported" {
            unsupported += 1;
            continue;
        }
        if verdict == example.expected {
            matched += 1;
        } else {
            mismatches += 1;
        }
    }
    Ok(Report {
        matched,
        mismatches,
        unsupported,
        calls_avoided: matched,
        eligible: mismatches == 0 && unsupported == 0 && matched > 0,
    })
}

pub fn switch_route(
    report: &Report,
    owner: bool,
    granted: bool,
    guest_request: bool,
) -> Result<bool, String> {
    if guest_request {
        return Err("a guest cannot promote itself".into());
    }
    if !owner || !granted || !report.eligible {
        return Ok(false);
    }
    Ok(true)
}

pub fn apply_route(root: &std::path::Path, switched: bool) -> Result<(), String> {
    std::fs::create_dir_all(root).map_err(|err| err.to_string())?;
    std::fs::write(
        root.join("route.txt"),
        if switched { "rule" } else { "guest" },
    )
    .map_err(|err| err.to_string())
}

pub fn rollback(root: &std::path::Path, owner: bool) -> Result<(), String> {
    if !owner {
        return Err("only the owner can revert".into());
    }
    apply_route(root, false)
}

pub fn model_calls(route: &str, supported: bool) -> u32 {
    if route == "rule" && supported {
        0
    } else {
        1
    }
}

pub fn verdict_name(verdict: Verdict) -> String {
    format!("{verdict:?}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hist(run: u64, kinds: &[Kind]) -> Vec<Sample> {
        kinds
            .iter()
            .enumerate()
            .map(|(idx, kind)| Sample {
                seq: idx as u64 + 1,
                run,
                kind: *kind,
            })
            .collect()
    }

    fn examples() -> Vec<Example> {
        vec![
            Example {
                samples: hist(1, &[Kind::Attached, Kind::CopyVerified, Kind::Detached]),
                expected: "Satisfied".into(),
            },
            Example {
                samples: hist(2, &[Kind::Attached, Kind::Detached]),
                expected: "Missing".into(),
            },
            Example {
                samples: hist(3, &[Kind::Attached, Kind::Gap, Kind::Detached]),
                expected: "Unknown".into(),
            },
            Example {
                samples: hist(4, &[Kind::Attached, Kind::Detached, Kind::CopyVerified]),
                expected: "Missing".into(),
            },
            Example {
                samples: hist(5, &[Kind::Attached, Kind::CopyVerified, Kind::Detached]),
                expected: "Satisfied".into(),
            },
            Example {
                samples: hist(6, &[Kind::Attached]),
                expected: "Watching".into(),
            },
        ]
    }

    #[test]
    fn f05_replay_switch_and_guest_refusal() {
        let report = replay(&examples()).unwrap();
        assert!(report.eligible, "{report:?}");
        assert!(switch_route(&report, true, true, false).unwrap());
        assert!(!switch_route(&report, true, false, false).unwrap());
        assert!(switch_route(&report, false, true, true).is_err());
        let mut bad = examples();
        bad[0].expected = "Missing".into();
        let failed = replay(&bad).unwrap();
        assert!(!failed.eligible);
        assert!(!switch_route(&failed, true, true, false).unwrap());
        let dir = std::env::temp_dir().join(format!("useless-f05-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        apply_route(&dir, true).unwrap();
        assert_eq!(model_calls("rule", true), 0);
        rollback(&dir, true).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("route.txt")).unwrap(),
            "guest"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
