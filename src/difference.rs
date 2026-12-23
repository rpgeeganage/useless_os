use crate::absence::{Kind, Sample};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CompareStatus {
    Same,
    Different,
    Inconclusive,
    Incomparable,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Difference {
    pub status: CompareStatus,
    pub stage: Option<String>,
    pub occurrence: Option<u32>,
    pub kind: Option<String>,
    pub reference_seq: Option<u64>,
    pub candidate_seq: Option<u64>,
}

pub fn compare(reference: &[Sample], candidate: &[Sample]) -> Difference {
    if reference.is_empty() || candidate.is_empty() {
        return status(CompareStatus::Incomparable);
    }
    let ref_run = reference[0].run;
    let cand_run = candidate[0].run;
    if reference.iter().any(|item| item.run != ref_run)
        || candidate.iter().any(|item| item.run != cand_run)
    {
        return status(CompareStatus::Incomparable);
    }
    if has_gap_before_close(reference) || has_gap_before_close(candidate) {
        return status(CompareStatus::Inconclusive);
    }
    let left = stages(reference);
    let right = stages(candidate);
    for item in &left {
        match right
            .iter()
            .find(|other| other.0 == item.0 && other.1 == item.1)
        {
            Some(_) => {}
            None => {
                return Difference {
                    status: CompareStatus::Different,
                    stage: Some(format!("{:?}", item.0)),
                    occurrence: Some(item.1),
                    kind: Some("missing".into()),
                    reference_seq: Some(item.2),
                    candidate_seq: surrounding(candidate),
                };
            }
        }
    }
    for item in &right {
        if !left
            .iter()
            .any(|other| other.0 == item.0 && other.1 == item.1)
        {
            return Difference {
                status: CompareStatus::Different,
                stage: Some(format!("{:?}", item.0)),
                occurrence: Some(item.1),
                kind: Some("extra".into()),
                reference_seq: surrounding(reference),
                candidate_seq: Some(item.2),
            };
        }
    }
    status(CompareStatus::Same)
}

fn stages(samples: &[Sample]) -> Vec<(Kind, u32, u64)> {
    let mut counts = std::collections::BTreeMap::<String, u32>::new();
    let mut out = Vec::new();
    for sample in samples {
        if sample.kind == Kind::Gap {
            continue;
        }
        let key = format!("{:?}", sample.kind);
        let next = counts.entry(key).or_insert(0);
        *next += 1;
        out.push((sample.kind, *next, sample.seq));
    }
    out
}

fn has_gap_before_close(samples: &[Sample]) -> bool {
    let close = samples.iter().position(|item| item.kind == Kind::Detached);
    let end = close.unwrap_or(samples.len());
    samples[..end].iter().any(|item| item.kind == Kind::Gap)
}

fn surrounding(samples: &[Sample]) -> Option<u64> {
    samples
        .iter()
        .find(|item| item.kind == Kind::Attached)
        .map(|item| item.seq)
}

fn status(status: CompareStatus) -> Difference {
    Difference {
        status,
        stage: None,
        occurrence: None,
        kind: None,
        reference_seq: None,
        candidate_seq: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(seq: u64, run: u64, kind: Kind) -> Sample {
        Sample { seq, run, kind }
    }

    #[test]
    fn f27_missing_verification() {
        let reference = vec![
            s(1, 7, Kind::Attached),
            s(2, 7, Kind::CopyVerified),
            s(3, 7, Kind::Detached),
        ];
        let candidate = vec![s(1, 8, Kind::Attached), s(3, 8, Kind::Detached)];
        let diff = compare(&reference, &candidate);
        assert_eq!(diff.status, CompareStatus::Different);
        assert_eq!(diff.kind.as_deref(), Some("missing"));
        assert!(diff.stage.unwrap().contains("CopyVerified"));
    }

    #[test]
    fn f27_clock_offset_is_same() {
        let reference = vec![
            s(10, 7, Kind::Attached),
            s(11, 7, Kind::CopyVerified),
            s(12, 7, Kind::Detached),
        ];
        let candidate = vec![
            s(40, 8, Kind::Attached),
            s(41, 8, Kind::CopyVerified),
            s(42, 8, Kind::Detached),
        ];
        assert_eq!(compare(&reference, &candidate).status, CompareStatus::Same);
    }

    #[test]
    fn f27_gap_is_inconclusive() {
        let reference = vec![
            s(1, 7, Kind::Attached),
            s(2, 7, Kind::CopyVerified),
            s(3, 7, Kind::Detached),
        ];
        let candidate = vec![
            s(1, 9, Kind::Attached),
            s(2, 9, Kind::Gap),
            s(3, 9, Kind::Detached),
        ];
        assert_eq!(
            compare(&reference, &candidate).status,
            CompareStatus::Inconclusive
        );
    }

    #[test]
    fn f27_repeated_stages_align() {
        let reference = vec![
            s(1, 7, Kind::Attached),
            s(2, 7, Kind::CopyVerified),
            s(3, 7, Kind::CopyVerified),
            s(4, 7, Kind::Detached),
        ];
        let candidate = vec![
            s(1, 8, Kind::Attached),
            s(2, 8, Kind::CopyVerified),
            s(3, 8, Kind::Detached),
        ];
        let diff = compare(&reference, &candidate);
        assert_eq!(diff.status, CompareStatus::Different);
        assert_eq!(diff.occurrence, Some(2));
    }
}
