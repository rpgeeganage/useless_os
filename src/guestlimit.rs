use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GuestSummary {
    pub guest_id: String,
    pub actions: Vec<String>,
    pub workspace: String,
    pub deadline: u64,
    pub output_limit: usize,
    pub isolation: String,
    pub stop_reason: Option<String>,
}

pub fn summary(guest_id: &str, actions: Vec<String>, timed_out: bool) -> GuestSummary {
    let mut actions = actions;
    actions
        .retain(|action| action != "script.run" && action != "code.run" && action != "code.write");
    GuestSummary {
        guest_id: guest_id.into(),
        actions,
        workspace: format!("workspace/agents/{guest_id}"),
        deadline: 30,
        output_limit: 4000,
        isolation: "workspace".into(),
        stop_reason: if timed_out {
            Some("timeout".into())
        } else {
            None
        },
    }
}

pub fn allows_path(guest_id: &str, path: &str) -> bool {
    !path.contains("..") && (path.starts_with(&format!("agents/{guest_id}")) || !path.contains('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f19_guest_limits_hide_execution() {
        let summary = summary(
            "notes",
            vec!["file.read".into(), "script.run".into(), "code.run".into()],
            false,
        );
        assert!(!summary.actions.iter().any(|item| item == "script.run"));
        assert!(!summary.actions.iter().any(|item| item == "code.run"));
        assert!(allows_path("notes", "note.txt"));
        assert!(!allows_path("notes", "../owner"));
        let timed = summary_timeout();
        assert_eq!(timed.stop_reason.as_deref(), Some("timeout"));
    }

    fn summary_timeout() -> GuestSummary {
        summary("notes", vec!["file.read".into()], true)
    }
}
