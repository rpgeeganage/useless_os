use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Attached,
    CopyVerified,
    Detached,
    Gap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sample {
    pub seq: u64,
    pub run: u64,
    pub kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Verdict {
    Watching,
    Satisfied,
    Missing,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub kinds: [Kind; 3],
}

pub fn teach(good: &[Sample], crossed_seq: u64) -> Result<Rule, String> {
    if good.is_empty() {
        return Err("good run has no samples".into());
    }
    let run = good[0].run;
    if good.iter().any(|sample| sample.run != run) {
        return Err("mixed runs".into());
    }
    if good.iter().any(|sample| sample.kind == Kind::Gap) {
        return Err("gaps are not allowed in a good run".into());
    }
    for window in good.windows(2) {
        if window[1].seq <= window[0].seq {
            if window[1].seq == window[0].seq {
                return Err("repeated sequence numbers".into());
            }
            return Err("unordered sequence numbers".into());
        }
    }
    let attached = good
        .iter()
        .filter(|sample| sample.kind == Kind::Attached)
        .count();
    let verified = good
        .iter()
        .filter(|sample| sample.kind == Kind::CopyVerified)
        .count();
    let detached = good
        .iter()
        .filter(|sample| sample.kind == Kind::Detached)
        .count();
    if attached != 1 || verified != 1 || detached != 1 || good.len() != 3 {
        return Err("good run must be exactly Attached, CopyVerified, Detached".into());
    }
    if good[0].kind != Kind::Attached
        || good[1].kind != Kind::CopyVerified
        || good[2].kind != Kind::Detached
    {
        return Err("good run is not ordered Attached, CopyVerified, Detached".into());
    }
    let selected = good
        .iter()
        .find(|sample| sample.seq == crossed_seq)
        .ok_or_else(|| "crossed sequence is not in the good run".to_string())?;
    if selected.kind != Kind::CopyVerified {
        return Err("crossed sequence must name CopyVerified".into());
    }
    if crossed_seq == good[0].seq || crossed_seq == good[good.len() - 1].seq {
        return Err("boundary selection is not allowed".into());
    }
    Ok(Rule {
        kinds: [Kind::Attached, Kind::CopyVerified, Kind::Detached],
    })
}

pub fn evaluate(rule: &Rule, run: u64, samples: &[Sample]) -> Verdict {
    let _ = rule;
    let filtered: Vec<&Sample> = samples.iter().filter(|sample| sample.run == run).collect();
    if filtered.is_empty() {
        return Verdict::Unknown;
    }
    for window in filtered.windows(2) {
        if window[1].seq <= window[0].seq {
            return Verdict::Unknown;
        }
    }
    if filtered.iter().any(|sample| sample.kind == Kind::Gap) {
        return Verdict::Unknown;
    }
    let Some(start_idx) = filtered
        .iter()
        .position(|sample| sample.kind == Kind::Attached)
    else {
        return Verdict::Unknown;
    };
    if filtered[..start_idx]
        .iter()
        .any(|sample| sample.kind == Kind::CopyVerified || sample.kind == Kind::Detached)
    {
        return Verdict::Unknown;
    }
    if filtered
        .iter()
        .filter(|sample| sample.kind == Kind::Attached)
        .count()
        != 1
    {
        return Verdict::Unknown;
    }
    let close_idx = filtered
        .iter()
        .enumerate()
        .skip(start_idx + 1)
        .find(|(_, sample)| sample.kind == Kind::Detached)
        .map(|(idx, _)| idx);
    let Some(close_idx) = close_idx else {
        if filtered
            .iter()
            .skip(start_idx + 1)
            .any(|sample| sample.kind == Kind::Detached)
        {
            return Verdict::Unknown;
        }
        return Verdict::Watching;
    };
    if filtered
        .iter()
        .filter(|sample| sample.kind == Kind::Detached)
        .count()
        != 1
    {
        return Verdict::Unknown;
    }
    let inside = &filtered[start_idx + 1..close_idx];
    if inside.iter().any(|sample| sample.kind == Kind::Attached) {
        return Verdict::Unknown;
    }
    if inside
        .iter()
        .any(|sample| sample.kind == Kind::CopyVerified)
    {
        Verdict::Satisfied
    } else {
        Verdict::Missing
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(seq: u64, run: u64, kind: Kind) -> Sample {
        Sample { seq, run, kind }
    }

    fn good_run() -> Vec<Sample> {
        vec![
            sample(1, 7, Kind::Attached),
            sample(2, 7, Kind::CopyVerified),
            sample(3, 7, Kind::Detached),
        ]
    }

    #[test]
    fn f01_teach_and_evaluate_omission() {
        let original = good_run();
        let before = original.clone();
        let rule = teach(&original, 2).expect("teach");
        assert_eq!(original, before);
        assert_eq!(evaluate(&rule, 7, &original), Verdict::Satisfied);

        let mut omitted = original.clone();
        omitted.retain(|item| item.seq != 2);
        for item in &mut omitted {
            item.run = 8;
        }
        assert_eq!(evaluate(&rule, 8, &omitted), Verdict::Missing);
    }

    #[test]
    fn f01_watching_open_run() {
        let rule = teach(&good_run(), 2).unwrap();
        let open = vec![
            sample(1, 9, Kind::Attached),
            sample(2, 9, Kind::CopyVerified),
        ];
        assert_eq!(evaluate(&rule, 9, &open), Verdict::Watching);
        let started = vec![sample(1, 10, Kind::Attached)];
        assert_eq!(evaluate(&rule, 10, &started), Verdict::Watching);
    }

    #[test]
    fn f01_unknown_gap_and_no_start() {
        let rule = teach(&good_run(), 2).unwrap();
        let gap = vec![
            sample(1, 11, Kind::Attached),
            sample(2, 11, Kind::Gap),
            sample(3, 11, Kind::Detached),
        ];
        assert_eq!(evaluate(&rule, 11, &gap), Verdict::Unknown);
        let no_start = vec![sample(3, 12, Kind::Detached)];
        assert_eq!(evaluate(&rule, 12, &no_start), Verdict::Unknown);
    }

    #[test]
    fn f01_other_run_or_after_detach_cannot_satisfy() {
        let rule = teach(&good_run(), 2).unwrap();
        let mut omitted = vec![
            sample(1, 8, Kind::Attached),
            sample(3, 8, Kind::Detached),
            sample(2, 7, Kind::CopyVerified),
        ];
        omitted.sort_by_key(|item| (item.run, item.seq));
        assert_eq!(evaluate(&rule, 8, &omitted), Verdict::Missing);

        let after = vec![
            sample(1, 8, Kind::Attached),
            sample(3, 8, Kind::Detached),
            sample(4, 8, Kind::CopyVerified),
        ];
        assert_eq!(evaluate(&rule, 8, &after), Verdict::Missing);
    }

    #[test]
    fn f01_teach_rejects_invalid_inputs() {
        let original = good_run();
        let before = original.clone();
        assert!(teach(&[], 2).is_err());
        let mixed = vec![
            sample(1, 7, Kind::Attached),
            sample(2, 8, Kind::CopyVerified),
            sample(3, 7, Kind::Detached),
        ];
        assert!(teach(&mixed, 2).unwrap_err().contains("mixed"));
        let gap = vec![
            sample(1, 7, Kind::Attached),
            sample(2, 7, Kind::Gap),
            sample(3, 7, Kind::Detached),
        ];
        assert!(teach(&gap, 2).unwrap_err().contains("gap"));
        let repeated = vec![
            sample(1, 7, Kind::Attached),
            sample(1, 7, Kind::CopyVerified),
            sample(3, 7, Kind::Detached),
        ];
        assert!(teach(&repeated, 1).unwrap_err().contains("repeated"));
        let unordered = vec![
            sample(3, 7, Kind::Attached),
            sample(2, 7, Kind::CopyVerified),
            sample(1, 7, Kind::Detached),
        ];
        assert!(teach(&unordered, 2).unwrap_err().contains("unordered"));
        assert!(teach(&original, 1).unwrap_err().contains("CopyVerified"));
        assert!(teach(&original, 3).unwrap_err().contains("CopyVerified"));
        assert!(teach(&original, 9).is_err());
        let ambiguous = vec![
            sample(1, 7, Kind::Attached),
            sample(2, 7, Kind::CopyVerified),
            sample(3, 7, Kind::CopyVerified),
            sample(4, 7, Kind::Detached),
        ];
        assert!(teach(&ambiguous, 2).is_err());
        assert_eq!(original, before);
    }

    #[test]
    fn f01_invalid_order_is_unknown() {
        let rule = teach(&good_run(), 2).unwrap();
        let bad = vec![sample(3, 13, Kind::Detached), sample(1, 13, Kind::Attached)];
        assert_eq!(evaluate(&rule, 13, &bad), Verdict::Unknown);
    }
}
