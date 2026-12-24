use crate::absence::{evaluate, teach, Kind, Sample, Verdict};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Classification {
    pub run: u64,
    pub outcome: String,
    pub simulated: bool,
    pub lead_time: Option<u64>,
}

pub fn classify(runs: &[(u64, Vec<Sample>, bool)]) -> Vec<Classification> {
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
    let rule = teach(&good, 2).unwrap();
    runs.iter()
        .map(|(run, samples, incident)| {
            let verdict = evaluate(&rule, *run, samples);
            let outcome = match (verdict, incident) {
                (Verdict::Unknown, _) => "unobservable",
                (Verdict::Missing, true) => "caught",
                (Verdict::Satisfied, true) => "missed",
                (Verdict::Missing, false) => "false_alarm",
                _ => "caught",
            };
            let warning = samples
                .iter()
                .find(|item| item.kind == Kind::Detached || item.kind == Kind::Gap)
                .map(|item| item.seq);
            let discovered = samples.last().map(|item| item.seq);
            let lead_time = match (outcome, warning, discovered) {
                ("caught", Some(warn), Some(found)) if found >= warn => Some(found - warn),
                _ => None,
            };
            Classification {
                run: *run,
                outcome: outcome.into(),
                simulated: true,
                lead_time,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(id: u64, kinds: &[Kind]) -> Vec<Sample> {
        kinds
            .iter()
            .enumerate()
            .map(|(i, kind)| Sample {
                seq: i as u64 + 1,
                run: id,
                kind: *kind,
            })
            .collect()
    }

    #[test]
    fn f21_four_distinct_outcomes() {
        let rows = classify(&[
            (1, run(1, &[Kind::Attached, Kind::Detached]), true),
            (
                2,
                run(2, &[Kind::Attached, Kind::CopyVerified, Kind::Detached]),
                true,
            ),
            (3, run(3, &[Kind::Attached, Kind::Detached]), false),
            (
                4,
                run(4, &[Kind::Attached, Kind::Gap, Kind::Detached]),
                true,
            ),
        ]);
        let outcomes: Vec<_> = rows.iter().map(|row| row.outcome.as_str()).collect();
        assert!(outcomes.contains(&"caught"));
        assert!(outcomes.contains(&"missed"));
        assert!(outcomes.contains(&"false_alarm"));
        assert!(outcomes.contains(&"unobservable"));
        assert!(rows.iter().all(|row| row.simulated));
        assert!(rows
            .iter()
            .any(|row| row.outcome == "caught" && row.lead_time.is_some()));
    }
}
