use crate::policy::Policy;
use crate::state::Home;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Actor {
    Owner,
    Guest,
    RemoteBody,
    RemoteMind,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EffectiveRights {
    pub allowed_actions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Denial {
    pub code: String,
    pub action: String,
}

pub fn actor_for(home: &Home, remote_body: bool, remote_mind: bool) -> Actor {
    if home.guest.is_some() {
        Actor::Guest
    } else if remote_body {
        Actor::RemoteBody
    } else if remote_mind {
        Actor::RemoteMind
    } else {
        Actor::Owner
    }
}

pub fn effective(home: &Home, policy: &Policy, actor: Actor) -> EffectiveRights {
    let mut allowed: Vec<String> = match actor {
        Actor::Owner => policy.actions.clone(),
        Actor::Guest => {
            let mut actions = policy.guest_subset().actions;
            actions.retain(|action| policy.allows(action));
            actions
        }
        Actor::RemoteBody => crate::caller::reduced_actions(policy),
        Actor::RemoteMind => {
            let mut actions = crate::caller::mind_actions(policy);
            for extra in ["handover.offer", "handover.accept"] {
                if policy.allows(extra) && !actions.iter().any(|item| item == extra) {
                    actions.push(extra.into());
                }
            }
            actions
        }
    };
    allowed.retain(|action| {
        if crate::factory::OPERATOR_ACTIONS.contains(&action.as_str())
            && !matches!(actor, Actor::Owner)
        {
            return false;
        }
        if matches!(actor, Actor::RemoteBody) {
            crate::caller::allows(policy, action)
        } else {
            policy.allows(action)
        }
    });
    let capacity = crate::capacity::current(home);
    allowed.retain(|action| capacity.allows(action).is_ok());
    allowed.sort();
    allowed.dedup();
    EffectiveRights {
        allowed_actions: allowed,
    }
}

pub fn advertised(
    home: &Home,
    policy: &Policy,
    actor: Actor,
    origin: crate::context::Origin,
) -> Vec<String> {
    let mut actions = effective(home, policy, actor).allowed_actions;
    if !matches!(origin, crate::context::Origin::Direct) {
        actions.retain(|action| {
            !crate::factory::OPERATOR_ACTIONS.contains(&action.as_str())
                && action != "script.run"
                && action != "code.run"
                && action != "code.write"
        });
    }
    if matches!(actor, Actor::RemoteMind | Actor::Guest | Actor::Owner)
        && !matches!(origin, crate::context::Origin::Direct)
    {
        actions.retain(|action| {
            action != "secret.store"
                && action != "mind.ask"
                && (!crate::factory::mutates(action)
                    || crate::factory::DELEGATED.contains(&action.as_str()))
        });
    }
    if origin == crate::context::Origin::A2c && crate::caller::current_caller().is_none() {
        actions.retain(|name| name != "factory.publish");
    }
    actions
}

pub fn allows(home: &Home, policy: &Policy, actor: Actor, action: &str) -> bool {
    effective(home, policy, actor)
        .allowed_actions
        .iter()
        .any(|item| item == action)
}

pub fn deny_reason(home: &Home, policy: &Policy, actor: Actor, action: &str) -> Denial {
    let code = if crate::capacity::allows(home, action).is_err() {
        "capacity"
    } else if !policy.allows(action)
        && !(matches!(actor, Actor::RemoteBody) && crate::caller::allows(policy, action))
    {
        "not_in_policy"
    } else if matches!(actor, Actor::Guest)
        && !policy
            .guest_subset()
            .actions
            .iter()
            .any(|item| item == action)
    {
        "guest_ceiling"
    } else if matches!(actor, Actor::RemoteMind | Actor::RemoteBody) {
        "channel"
    } else {
        "denied"
    };
    Denial {
        code: code.into(),
        action: action.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::{FilesystemPolicy, GuestPolicy, LlmPolicy, NetworkPolicy};

    fn policy(actions: &[&str]) -> Policy {
        Policy {
            version: 1,
            filesystem: FilesystemPolicy {
                read: vec!["workspace".into()],
                write: vec!["workspace".into()],
            },
            network: NetworkPolicy {
                default: "deny".into(),
                allow: vec![],
            },
            guests: GuestPolicy { max: 1 },
            llm: LlmPolicy::default(),
            actions: actions.iter().map(|item| (*item).to_string()).collect(),
        }
    }

    fn home() -> (std::path::PathBuf, Home) {
        let root = std::env::temp_dir().join(format!(
            "useless-f07-{}-{}",
            std::process::id(),
            hex::encode(rand::random::<[u8; 4]>())
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        (root.clone(), Home::new(&root))
    }

    #[test]
    fn f07_guest_gets_only_signed_health() {
        let (_root, home) = home();
        let signed = policy(&["health.read", "pkg.install"]);
        let rights = effective(&home, &signed, Actor::Guest);
        assert_eq!(rights.allowed_actions, vec!["health.read".to_string()]);
        let empty = effective(&home, &policy(&["pkg.install"]), Actor::Guest);
        assert!(empty.allowed_actions.is_empty());
        let _ = std::fs::remove_dir_all(_root);
    }

    #[test]
    fn f07_capacity_removes_limited_actions() {
        let (root, home) = home();
        std::fs::write(root.join("capacity.stub"), "ram_kb 1048576\ncpu_count 1\n").unwrap();
        let signed = policy(&["health.read", "script.run"]);
        let rights = effective(&home, &signed, Actor::Owner);
        assert!(rights
            .allowed_actions
            .iter()
            .any(|item| item == "health.read"));
        assert!(!rights
            .allowed_actions
            .iter()
            .any(|item| item == "script.run"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn f07_unsupported_action_has_stable_reason() {
        let (_root, home) = home();
        let denial = deny_reason(
            &home,
            &policy(&["health.read"]),
            Actor::Guest,
            "pkg.install",
        );
        assert_eq!(denial.code, "not_in_policy");
        assert!(!denial.code.contains("pkg"));
        let _ = std::fs::remove_dir_all(_root);
    }
}
