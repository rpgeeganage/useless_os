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
}

impl Default for LlmPolicy {
    fn default() -> Self {
        Self {
            drivers: vec!["stub".into(), "llama.cpp".into(), "openai".into()],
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
        if self.actions.is_empty() {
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
            "script.run".into(),
            "code.write".into(),
            "code.run".into(),
            "calendar.add".into(),
            "calendar.list".into(),
            "calendar.cancel".into(),
            "mail.send".into(),
            "mail.list".into(),
            "mail.read".into(),
            "mail.delete".into(),
        ];
        subset
    }
}
