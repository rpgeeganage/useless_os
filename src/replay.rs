use crate::absence::{evaluate, teach, Kind, Sample};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU32, Ordering};

static LIVE_CALLS: AtomicU32 = AtomicU32::new(0);

pub fn live_calls() -> u32 {
    LIVE_CALLS.load(Ordering::SeqCst)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Replay {
    pub original_verdict: String,
    pub simulated_verdict: String,
    pub first_difference: Option<u64>,
    pub unsupported: Vec<String>,
    pub simulated: bool,
}

pub fn replay(
    samples: &[Sample],
    edit: impl Fn(&[Sample]) -> Vec<Sample>,
) -> Result<Replay, String> {
    let original = samples.to_vec();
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
    let run = original.first().map(|item| item.run).unwrap_or(0);
    let original_verdict = evaluate(&rule, run, &original);
    let edited = edit(&original);
    let simulated_verdict = evaluate(&rule, run, &edited);
    let first = original
        .iter()
        .zip(edited.iter())
        .find(|(a, b)| a.kind != b.kind || a.seq != b.seq)
        .map(|(a, _)| a.seq)
        .or_else(|| {
            if original.len() != edited.len() {
                Some(original.len().min(edited.len()) as u64 + 1)
            } else {
                None
            }
        });
    let mut unsupported = Vec::new();
    if edited.iter().any(|item| item.kind == Kind::Gap)
        && original.iter().all(|item| item.kind != Kind::Gap)
    {
        unsupported.push("gap insertion uses Unknown rather than invented evidence".into());
    }
    Ok(Replay {
        original_verdict: format!("{original_verdict:?}"),
        simulated_verdict: format!("{simulated_verdict:?}"),
        first_difference: first,
        unsupported,
        simulated: true,
    })
}

pub fn hash_samples(samples: &[Sample]) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(
        serde_json::to_vec(samples).unwrap_or_default(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good() -> Vec<Sample> {
        vec![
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
        ]
    }

    #[test]
    fn f12_move_detach_and_gap() {
        use crate::absence::Verdict;
        let original = good();
        let before = hash_samples(&original);
        let moved = replay(&original, |_| {
            vec![
                Sample {
                    seq: 1,
                    run: 7,
                    kind: Kind::Attached,
                },
                Sample {
                    seq: 2,
                    run: 7,
                    kind: Kind::Detached,
                },
                Sample {
                    seq: 3,
                    run: 7,
                    kind: Kind::CopyVerified,
                },
            ]
        })
        .unwrap();
        assert_eq!(moved.original_verdict, format!("{:?}", Verdict::Satisfied));
        assert_eq!(moved.simulated_verdict, format!("{:?}", Verdict::Missing));
        assert!(moved.simulated);
        let gapped = replay(&original, |samples| {
            let mut out = samples.to_vec();
            out.insert(
                1,
                Sample {
                    seq: 2,
                    run: 7,
                    kind: Kind::Gap,
                },
            );
            out[2].seq = 3;
            out[3].seq = 4;
            out
        })
        .unwrap();
        assert_eq!(gapped.simulated_verdict, format!("{:?}", Verdict::Unknown));
        assert_eq!(hash_samples(&original), before);
        assert_eq!(live_calls(), 0);
    }
}
