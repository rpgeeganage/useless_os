use crate::absence::{evaluate, teach, Kind, Sample, Verdict};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Rehearsal {
    pub schema: u32,
    pub simulated: bool,
    pub satisfied_run: u64,
    pub missing_run: u64,
    pub unknown_run: u64,
    pub omitted_seq: u64,
}

pub type SampleRuns = (Vec<Sample>, Vec<Sample>, Vec<Sample>);

pub fn samples_for(target: &str) -> Result<SampleRuns, String> {
    if target != "import.v1" {
        return Err("unsupported target".into());
    }
    let run7 = vec![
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
    let run8 = vec![
        Sample {
            seq: 1,
            run: 8,
            kind: Kind::Attached,
        },
        Sample {
            seq: 3,
            run: 8,
            kind: Kind::Detached,
        },
    ];
    let run9 = vec![
        Sample {
            seq: 1,
            run: 9,
            kind: Kind::Attached,
        },
        Sample {
            seq: 2,
            run: 9,
            kind: Kind::Gap,
        },
        Sample {
            seq: 3,
            run: 9,
            kind: Kind::Detached,
        },
    ];
    Ok((run7, run8, run9))
}

pub fn rehearse(target: &str, text: Option<&str>) -> Result<Rehearsal, String> {
    if text
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .is_some()
    {
        return Err("watch.rehearse does not accept free text".into());
    }
    let (run7, run8, run9) = samples_for(target)?;
    let rule = teach(&run7, 2)?;
    let satisfied = evaluate(&rule, 7, &run7);
    let missing = evaluate(&rule, 8, &run8);
    let unknown = evaluate(&rule, 9, &run9);
    if satisfied != Verdict::Satisfied || missing != Verdict::Missing || unknown != Verdict::Unknown
    {
        return Err("rehearsal verdicts did not match the rule".into());
    }
    Ok(Rehearsal {
        schema: 1,
        simulated: true,
        satisfied_run: 7,
        missing_run: 8,
        unknown_run: 9,
        omitted_seq: 2,
    })
}

pub fn rehearse_json(target: &str, text: Option<&str>) -> Result<String, String> {
    let result = rehearse(target, text)?;
    serde_json::to_string(&result).map_err(|err| err.to_string())
}

pub fn verdicts_from(samples: &[Sample], run: u64) -> Result<Verdict, String> {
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
    Ok(evaluate(&rule, run, samples))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f26_helper_computes_verdicts() {
        let result = rehearse("import.v1", None).unwrap();
        assert_eq!(
            result,
            Rehearsal {
                schema: 1,
                simulated: true,
                satisfied_run: 7,
                missing_run: 8,
                unknown_run: 9,
                omitted_seq: 2,
            }
        );
        assert!(rehearse("other", None).is_err());
        assert!(rehearse("import.v1", Some("please")).is_err());
    }

    #[test]
    fn f26_varied_samples_change_output() {
        let open = vec![Sample {
            seq: 1,
            run: 10,
            kind: Kind::Attached,
        }];
        assert_eq!(verdicts_from(&open, 10).unwrap(), Verdict::Watching);
        let complete = samples_for("import.v1").unwrap().0;
        assert_eq!(verdicts_from(&complete, 7).unwrap(), Verdict::Satisfied);
    }
}
