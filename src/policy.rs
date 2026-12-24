use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PolicyError {
    #[error("policy is invalid: {0}")]
    Invalid(String),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Policy {
    pub version: u32,
    pub filesystem: FilesystemPolicy,
    pub network: NetworkPolicy,
    pub guests: GuestPolicy,
    #[serde(default)]
    pub llm: LlmPolicy,
    pub actions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilesystemPolicy {
    pub read: Vec<String>,
    pub write: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkPolicy {
    pub default: String,
    pub allow: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuestPolicy {
    pub max: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmPolicy {
    pub drivers: Vec<String>,
    #[serde(default)]
    pub remote_endpoint: Option<String>,
    #[serde(default)]
    pub remote_model: Option<String>,
    #[serde(default)]
    pub input_classes: Vec<String>,
    #[serde(default)]
    pub timeout_s: Option<u64>,
    #[serde(default)]
    pub cost_budget: Option<u64>,
}

impl Default for LlmPolicy {
    fn default() -> Self {
        Self {
            drivers: vec!["stub".into(), "llama.cpp".into(), "openai".into()],
            remote_endpoint: None,
            remote_model: None,
            input_classes: Vec::new(),
            timeout_s: None,
            cost_budget: None,
        }
    }
}

impl Policy {
    pub fn parse(raw: &str) -> Result<Self, PolicyError> {
        let policy: Policy = serde_json::from_str(raw)?;
        policy.validate()?;
        Ok(policy)
    }

    pub fn validate(&self) -> Result<(), PolicyError> {
        if self.version != 1 {
            return Err(PolicyError::Invalid("unsupported policy version".into()));
        }
        if self.network.default != "deny" {
            return Err(PolicyError::Invalid(
                "network default must be deny in this experiment".into(),
            ));
        }
        if self.actions.is_empty() && self.guests.max > 0 {
            return Err(PolicyError::Invalid("actions must not be empty".into()));
        }
        if self.llm.drivers.is_empty() {
            return Err(PolicyError::Invalid("llm drivers must not be empty".into()));
        }
        Ok(())
    }

    pub fn allows(&self, action: &str) -> bool {
        self.actions.iter().any(|allowed| allowed == action)
    }

    pub fn can_read(&self, root: &str) -> bool {
        self.filesystem.read.iter().any(|allowed| allowed == root)
    }

    pub fn can_write(&self, root: &str) -> bool {
        self.filesystem.write.iter().any(|allowed| allowed == root)
    }

    pub fn allows_driver(&self, driver: &str) -> bool {
        self.llm.drivers.iter().any(|allowed| allowed == driver)
    }

    pub fn allows_host(&self, host: &str) -> bool {
        self.network
            .allow
            .iter()
            .any(|allowed| allowed == "*" || allowed.eq_ignore_ascii_case(host))
    }

    pub fn guest_subset(&self) -> Self {
        let mut subset = self.clone();
        subset.guests.max = 0;
        subset.actions = vec![
            "self.read".into(),
            "prompt.read".into(),
            "skill.list".into(),
            "skill.read".into(),
            "file.read".into(),
            "file.write".into(),
            "file.append".into(),
            "file.delete".into(),
            "file.copy".into(),
            "file.move".into(),
            "file.find".into(),
            "file.download".into(),
            "dir.pwd".into(),
            "dir.list".into(),
            "dir.chdir".into(),
            "dir.make".into(),
            "dir.delete".into(),
            "dir.copy".into(),
            "net.fetch".into(),
            "browse.open".into(),
            "media.show".into(),
            "net.status".into(),
            "net.conn".into(),
            "time.read".into(),
            "health.read".into(),
            "disk.read".into(),
            "proc.list".into(),
            "svc.list".into(),
            "svc.status".into(),
            "file.stat".into(),
            "file.pack".into(),
            "file.unpack".into(),
            "world.read".into(),
            "world.write".into(),
            "world.find".into(),
            "world.forget".into(),
            "remind.set".into(),
            "remind.list".into(),
            "remind.cancel".into(),
            "capacity.read".into(),
            "memory.read".into(),
            "memory.write".into(),
            "memory.find".into(),
            "memory.forget".into(),
            // F19: guests cannot run scripts or code.
            "calendar.add".into(),
            "calendar.list".into(),
            "calendar.cancel".into(),
            "mail.send".into(),
            "mail.list".into(),
            "mail.read".into(),
            "mail.delete".into(),
        ];
        subset.actions.retain(|action| self.allows(action));
        subset
    }

    pub fn clamp_guest(&self, signed: &Self) -> Self {
        let mut clamped = self.clone();
        clamped.guests.max = 0;
        clamped.filesystem.read.retain(|root| signed.can_read(root));
        clamped
            .filesystem
            .write
            .retain(|root| signed.can_write(root));
        clamped.network.default = signed.network.default.clone();
        let guest_wild = clamped.network.allow.iter().any(|host| host == "*");
        let signed_wild = signed.network.allow.iter().any(|host| host == "*");
        if guest_wild && !signed_wild {
            clamped.network.allow = signed.network.allow.clone();
        } else if signed_wild {
            clamped
                .network
                .allow
                .retain(|host| signed.allows_host(host) || host == "*");
        } else {
            clamped
                .network
                .allow
                .retain(|host| signed.allows_host(host));
        }
        clamped
            .actions
            .retain(|action| signed.allows(action) && self.allows(action));
        let ceiling = signed.guest_subset();
        clamped
            .actions
            .retain(|action| ceiling.actions.iter().any(|allowed| allowed == action));
        clamped
            .llm
            .drivers
            .retain(|driver| signed.allows_driver(driver));
        clamped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn f07_guest_subset_intersects_signed_actions() {
        let signed = policy(&["health.read", "pkg.install"]);
        let subset = signed.guest_subset();
        assert_eq!(subset.actions, vec!["health.read".to_string()]);
        let none = policy(&["pkg.install"]).guest_subset();
        assert!(none.actions.is_empty());
    }

    #[test]
    fn f07_stale_saved_guest_policy_is_clamped() {
        let signed = policy(&["health.read"]);
        let stale = policy(&["health.read", "file.write", "pkg.install"]);
        let clamped = stale.clamp_guest(&signed);
        assert_eq!(clamped.actions, vec!["health.read".to_string()]);
        assert!(!clamped.allows("file.write"));
        assert!(clamped.actions.is_empty() || clamped.allows("health.read"));
    }

    fn t01_parse(actions: &str) -> Policy {
        Policy::parse(&format!(
            r#"{{
              "version": 1,
              "filesystem": {{ "read": ["workspace", "prompt", "skills"], "write": ["workspace"] }},
              "network": {{ "default": "deny", "allow": [] }},
              "guests": {{ "max": 1 }},
              "actions": {actions}
            }}"#
        ))
        .unwrap()
    }

    #[test]
    fn t01_guest_subset_keeps_signed_health_only() {
        let signed = t01_parse(r#"["health.read","pkg.install"]"#);
        let subset = signed.guest_subset();
        assert_eq!(subset.actions, vec!["health.read".to_string()]);
        assert_eq!(subset.guests.max, 0);
        assert_eq!(signed.guests.max, 1);
        assert!(signed.allows("pkg.install"));
        assert!(signed.allows("health.read"));
        assert!(!subset.allows("file.write"));
        assert!(!subset.allows("script.run"));
    }

    #[test]
    fn t01_guest_subset_is_empty_without_guest_actions() {
        let signed = t01_parse(r#"["pkg.install"]"#);
        let subset = signed.guest_subset();
        assert!(subset.actions.is_empty());
        assert_eq!(subset.guests.max, 0);
        assert_eq!(signed.guests.max, 1);
        assert!(signed.allows("pkg.install"));
        assert!(!subset.allows("file.write"));
        assert!(!subset.allows("script.run"));
    }

    #[test]
    fn t02_clamp_intersects_roots_hosts_and_drivers() {
        let mut signed = t01_parse(r#"["health.read","file.read"]"#);
        signed.filesystem.write.clear();
        signed.network.allow = vec!["good.example".into()];
        signed.llm.drivers = vec!["stub".into()];
        let mut stale = t01_parse(r#"["health.read","file.read","file.write"]"#);
        stale.filesystem.write = vec!["workspace".into(), "prompt".into()];
        stale.network.allow = vec!["*".into()];
        stale.llm.drivers = vec!["stub".into(), "openai".into(), "llama.cpp".into()];
        let clamped = stale.clamp_guest(&signed);
        assert_eq!(
            clamped.actions,
            vec!["health.read".to_string(), "file.read".to_string()]
        );
        assert_eq!(clamped.filesystem.write, Vec::<String>::new());
        assert_eq!(clamped.network.allow, vec!["good.example".to_string()]);
        assert_eq!(clamped.llm.drivers, vec!["stub".to_string()]);
        assert_eq!(clamped.guests.max, 0);

        let mut signed_wild = signed.clone();
        signed_wild.network.allow = vec!["*".into()];
        let mut stale_host = stale.clone();
        stale_host.network.allow = vec!["good.example".into()];
        let wild = stale_host.clamp_guest(&signed_wild);
        assert_eq!(wild.network.allow, vec!["good.example".to_string()]);

        let empty = policy(&["pkg.install"]).clamp_guest(&policy(&["pkg.install"]));
        assert!(empty.actions.is_empty());
    }

    #[test]
    fn t03_guest_ceiling_excludes_script_and_code() {
        let signed =
            t01_parse(r#"["health.read","script.run","code.write","code.run","file.read"]"#);
        let subset = signed.guest_subset();
        assert!(subset.allows("health.read"));
        assert!(subset.allows("file.read"));
        assert!(!subset.allows("script.run"));
        assert!(!subset.allows("code.run"));
        assert!(!subset.allows("code.write"));
        let stale = policy(&["script.run", "code.run", "file.read", "health.read"]);
        let clamped = stale.clamp_guest(&signed);
        assert!(!clamped.allows("script.run"));
        assert!(!clamped.allows("code.run"));
        assert!(clamped.allows("file.read"));
    }
}
