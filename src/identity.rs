use crate::state::Home;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum IdentityKind {
    Operator,
    Named,
    LocalDevelopment,
    Unauthenticated,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    pub kind: IdentityKind,
    pub enrollment_id: String,
    pub label: Option<String>,
    pub channel: String,
}

impl Identity {
    pub fn named_id(&self) -> Option<String> {
        if self.kind == IdentityKind::Named {
            Some(self.enrollment_id.clone())
        } else {
            None
        }
    }

    pub fn is_unauthenticated(&self) -> bool {
        self.kind == IdentityKind::Unauthenticated
    }
}

pub fn resolve(home: &Home, token: &str, listen: &str, channel: &str, auth_on: bool) -> Identity {
    if !token.is_empty() {
        if crate::auth::ensure_web_token(home).ok().as_deref() == Some(token) {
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
        return unauthenticated(channel);
    }
    if !auth_on && !crate::auth::listen_is_public(listen) {
        return Identity {
            kind: IdentityKind::LocalDevelopment,
            enrollment_id: "loopback".into(),
            label: None,
            channel: channel.into(),
        };
    }
    unauthenticated(channel)
}

fn unauthenticated(channel: &str) -> Identity {
    Identity {
        kind: IdentityKind::Unauthenticated,
        enrollment_id: "anonymous".into(),
        label: None,
        channel: channel.into(),
    }
}

pub fn named_route_allowed(path: &str) -> bool {
    named_route_allowed_for("POST", path) || named_route_allowed_for("GET", path)
}

pub fn named_route_allowed_for(method: &str, path: &str) -> bool {
    matches!(
        (method, path),
        ("GET", "/")
            | ("GET", "/app.css")
            | ("GET", "/app.js")
            | ("GET", "/logo.svg")
            | ("GET", "/vendor/wterm.js")
            | ("GET", "/vendor/wterm.css")
            | ("GET", "/api/hello")
            | ("POST", "/api/login")
            | ("GET", "/.well-known/agent-card.json")
            | ("POST", "/a2a")
            | ("POST", "/acp")
            | ("POST", "/a2c")
            | ("GET", "/a2c/tools")
            | ("GET", "/a2c/metrics")
    )
}

pub fn history_path(
    home: &Home,
    identity: &Identity,
    protocol: &str,
    session: Option<&str>,
) -> PathBuf {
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
        IdentityKind::Named => home.root.join("actors").join(&identity.enrollment_id),
        _ => home.owner_workspace_dir(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_home() -> (std::path::PathBuf, Home) {
        let root = std::env::temp_dir().join(format!(
            "useless-t04-{}-{}",
            std::process::id(),
            hex::encode(rand::random::<[u8; 4]>())
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("secrets")).unwrap();
        (root.clone(), Home::new(root))
    }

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

    #[test]
    fn t04_resolve_table_never_promotes_unknown_to_operator() {
        let (root, home) = temp_home();
        let open = resolve(&home, "", "127.0.0.1:8787", "web", false);
        assert_eq!(open.kind, IdentityKind::LocalDevelopment);
        let public = resolve(&home, "", "0.0.0.0:8787", "web", false);
        assert_eq!(public.kind, IdentityKind::Unauthenticated);
        let offered = resolve(&home, "not-a-token", "127.0.0.1:8787", "web", false);
        assert_eq!(offered.kind, IdentityKind::Unauthenticated);
        assert_ne!(offered.kind, IdentityKind::Operator);

        fs::write(home.secrets_dir().join("web.token"), "operator-token\n").unwrap();
        let operator = resolve(&home, "operator-token", "127.0.0.1:8787", "web", true);
        assert_eq!(operator.kind, IdentityKind::Operator);

        fs::write(
            crate::auth::callers_path(&home),
            r#"{"desk":{"token":"desk-token","id":"enr-desk"}}"#,
        )
        .unwrap();
        let named = resolve(&home, "desk-token", "127.0.0.1:8787", "a2a", true);
        assert_eq!(named.kind, IdentityKind::Named);
        assert_eq!(named.label.as_deref(), Some("desk"));
        assert_eq!(named.enrollment_id, "enr-desk");

        fs::write(crate::auth::callers_path(&home), "{}").unwrap();
        let revoked = resolve(&home, "desk-token", "127.0.0.1:8787", "a2a", true);
        assert_eq!(revoked.kind, IdentityKind::Unauthenticated);
        let unknown = resolve(&home, "missing", "127.0.0.1:8787", "web", true);
        assert_eq!(unknown.kind, IdentityKind::Unauthenticated);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn t05_named_routes_match_method_and_path() {
        assert!(named_route_allowed_for("POST", "/a2a"));
        assert!(named_route_allowed_for("POST", "/acp"));
        assert!(named_route_allowed_for("POST", "/a2c"));
        assert!(named_route_allowed_for("GET", "/a2c/tools"));
        assert!(!named_route_allowed_for("GET", "/a2a"));
        assert!(!named_route_allowed_for("GET", "/api/turn"));
        assert!(!named_route_allowed_for("POST", "/api/turn"));
        assert!(!named_route_allowed_for("GET", "/api/history"));
        assert!(!named_route_allowed_for("GET", "/api/secret"));
        assert!(!named_route_allowed_for("GET", "/api/status"));
        assert!(!named_route_allowed_for("POST", "/api/callers"));
        assert!(!named_route_allowed_for("POST", "/api/invented"));
    }
}
