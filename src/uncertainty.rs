use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Observation {
    pub id: String,
    pub yes: Vec<String>,
    pub no: Vec<String>,
    pub intrusive: u32,
}

pub fn choose(
    candidates: &[String],
    observations: &[Observation],
    local_settled: bool,
) -> Option<String> {
    if local_settled || candidates.len() <= 1 {
        return None;
    }
    let mut best: Option<&Observation> = None;
    for obs in observations {
        if obs.yes.is_empty() || obs.no.is_empty() {
            continue;
        }
        let worst = obs.yes.len().max(obs.no.len());
        match best {
            None => best = Some(obs),
            Some(current) => {
                let current_worst = current.yes.len().max(current.no.len());
                if worst < current_worst
                    || (worst == current_worst && obs.intrusive < current.intrusive)
                    || (worst == current_worst
                        && obs.intrusive == current.intrusive
                        && obs.id < current.id)
                {
                    best = Some(obs);
                }
            }
        }
    }
    best.map(|obs| obs.id.clone())
}

pub fn accept_reply(task: &str, reply_task: &str, late: bool, refused: bool) -> &'static str {
    accept_reply_at(task, reply_task, late, refused, false)
}

pub fn accept_reply_at(
    task: &str,
    reply_task: &str,
    late: bool,
    refused: bool,
    timed_out: bool,
) -> &'static str {
    if timed_out || refused || late || task != reply_task {
        "unresolved"
    } else {
        "resolved"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f28_prefers_even_split_and_rejects_bad_replies() {
        let candidates = vec!["a".into(), "b".into(), "c".into(), "d".into()];
        let even = Observation {
            id: "even".into(),
            yes: vec!["a".into(), "b".into()],
            no: vec!["c".into(), "d".into()],
            intrusive: 2,
        };
        let uneven = Observation {
            id: "uneven".into(),
            yes: vec!["a".into()],
            no: vec!["b".into(), "c".into(), "d".into()],
            intrusive: 1,
        };
        let irrelevant = Observation {
            id: "noop".into(),
            yes: candidates.clone(),
            no: vec![],
            intrusive: 0,
        };
        assert_eq!(
            choose(&candidates, &[even.clone(), uneven, irrelevant], false).as_deref(),
            Some("even")
        );
        assert!(choose(&candidates, &[even], true).is_none());
        assert_eq!(accept_reply("t1", "t1", true, false), "unresolved");
        assert_eq!(accept_reply("t1", "t2", false, false), "unresolved");
        assert_eq!(accept_reply("t1", "t1", false, true), "unresolved");
        assert_eq!(
            accept_reply_at("t1", "t1", false, false, true),
            "unresolved"
        );
        assert_eq!(accept_reply("t1", "t1", false, false), "resolved");
    }
}
