use crate::state::Home;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum IdentityKind {
    Operator,
    Named,
    Loopback,
    Anonymous,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    pub kind: IdentityKind,
    pub enrollment_id: String,
    pub label: Option<String>,
    pub channel: String,
}

pub fn resolve(
    home: &Home,
    token: &str,
    listen: &str,
    channel: &str,
    auth_on: bool,
) -> Identity {
    if !token.is_empty() {
        if crate::auth::ensure_web_token(home)
            .ok()
            .as_deref()
            == Some(token)
        {
            return Identity {
                kind: IdentityKind::Operator,
                enrollment_id: "operator".into(),
                label: Some("operator".into()),
                channel: channel.into(),
            };
        }
        if let Some(id) = crate::auth::enrollment_id(home, token) {
            return Identity {
                kind: IdentityKind::Named,
                enrollment_id: id,
                label: crate::auth::caller_name(home, token),
                channel: channel.into(),
            };
        }
    }
    if !auth_on && !crate::auth::listen_is_public(listen) {
        return Identity {
            kind: IdentityKind::Loopback,
            enrollment_id: "loopback".into(),
            label: None,
            channel: channel.into(),
        };
    }
    Identity {
        kind: IdentityKind::Anonymous,
        enrollment_id: "anonymous".into(),
        label: None,
        channel: channel.into(),
    }
}

pub fn named_route_allowed(path: &str) -> bool {
    matches!(
        path,
        "/" | "/app.css"
            | "/app.js"
            | "/logo.svg"
            | "/vendor/wterm.js"
            | "/vendor/wterm.css"
            | "/api/hello"
            | "/api/login"
            | "/.well-known/agent-card.json"
            | "/a2a"
            | "/acp"
            | "/a2c"
            | "/a2c/tools"
    )
}

pub fn history_path(home: &Home, identity: &Identity, protocol: &str, session: Option<&str>) -> PathBuf {
    match identity.kind {
        IdentityKind::Named => {
            let mut path = home
                .mind_dir()
                .join("callers")
                .join(&identity.enrollment_id)
                .join(protocol);
            if let Some(session) = session.filter(|value| !value.is_empty()) {
                path = path.join(session);
            }
            path.join("history.jsonl")
        }
        _ => home.mind_dir().join("history.jsonl"),
    }
}

pub fn workspace_for(home: &Home, identity: &Identity) -> PathBuf {
    match identity.kind {
        IdentityKind::Named => home
            .root
            .join("workspace")
            .join("callers")
            .join(&identity.enrollment_id),
        _ => home.owner_workspace_dir(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f08_history_selector_separates_named_callers() {
        let home = Home::new("/tmp/useless-f08-select");
        let desk = Identity {
            kind: IdentityKind::Named,
            enrollment_id: "enr-desk".into(),
            label: Some("desk".into()),
            channel: "a2a".into(),
        };
        let night = Identity {
            kind: IdentityKind::Named,
            enrollment_id: "enr-night".into(),
            label: Some("night".into()),
            channel: "a2a".into(),
        };
        let desk_path = history_path(&home, &desk, "a2a", None);
        let night_path = history_path(&home, &night, "a2a", None);
        assert_ne!(desk_path, night_path);
        assert!(desk_path.to_string_lossy().contains("enr-desk"));
        let owner = Identity {
            kind: IdentityKind::Operator,
            enrollment_id: "operator".into(),
            label: Some("operator".into()),
            channel: "web".into(),
        };
        assert!(history_path(&home, &owner, "web", None)
            .to_string_lossy()
            .ends_with("history.jsonl"));
        assert!(!named_route_allowed("/api/turn"));
        assert!(named_route_allowed("/a2c"));
    }
}
