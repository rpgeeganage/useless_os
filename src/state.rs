use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum StateError {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("device is not initialized")]
    NotInitialized,
    #[error("device is not booted")]
    NotBooted,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub trusted_dir: PathBuf,
    pub owner_pub: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuestRecord {
    pub name: String,
    pub pid: u32,
    pub alive: bool,
    #[serde(default)]
    pub job: String,
    #[serde(default)]
    pub stopped: bool,
}

#[derive(Debug, Clone)]
pub struct Home {
    pub root: PathBuf,
    pub guest: Option<String>,
}

impl Home {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            guest: None,
        }
    }

    pub fn for_guest(root: impl Into<PathBuf>, name: impl Into<String>) -> Self {
        Self {
            root: root.into(),
            guest: Some(name.into()),
        }
    }

    pub fn config_path(&self) -> PathBuf {
        self.root.join("config.json")
    }

    pub fn owner_key_path(&self) -> PathBuf {
        self.root.join("owner.key")
    }

    pub fn vault_dir(&self) -> PathBuf {
        self.root.join("vault")
    }

    pub fn llm_state_path(&self) -> PathBuf {
        self.root.join("llm.json")
    }

    pub fn workspace_dir(&self) -> PathBuf {
        match &self.guest {
            Some(name) => self.root.join("workspace").join("agents").join(name),
            None => {
                if let Some(id) = crate::caller::current_caller() {
                    self.root.join("workspace").join("callers").join(id)
                } else {
                    self.root.join("workspace")
                }
            }
        }
    }

    pub fn owner_workspace_dir(&self) -> PathBuf {
        self.root.join("workspace")
    }

    pub fn agents_dir(&self) -> PathBuf {
        self.root.join("agents")
    }

    pub fn agent_dir(&self, name: &str) -> PathBuf {
        self.agents_dir().join(name)
    }

    pub fn cwd_path(&self) -> PathBuf {
        match &self.guest {
            Some(name) => self.agent_dir(name).join("cwd"),
            None => {
                if let Some(id) = crate::caller::current_caller() {
                    self.root
                        .join("workspace")
                        .join("callers")
                        .join(id)
                        .join("cwd")
                } else {
                    self.root.join("cwd")
                }
            }
        }
    }

    pub fn model_lock_path(&self) -> PathBuf {
        self.root.join("model.lock")
    }

    pub fn mind_dir(&self) -> PathBuf {
        self.root.join("mind")
    }

    pub fn history_path(&self) -> PathBuf {
        match &self.guest {
            Some(name) => self.agent_dir(name).join("history.jsonl"),
            None => {
                if let Some(id) = crate::caller::current_caller() {
                    self.mind_dir()
                        .join("callers")
                        .join(id)
                        .join(crate::caller::current_channel())
                        .join("history.jsonl")
                } else {
                    self.mind_dir().join("history.jsonl")
                }
            }
        }
    }

    pub fn owner_pid_path(&self) -> PathBuf {
        self.root.join("owner.pid")
    }

    pub fn owner_port_path(&self) -> PathBuf {
        self.root.join("owner.port")
    }

    pub fn owner_busy_path(&self) -> PathBuf {
        self.mind_dir().join("busy")
    }

    pub fn llama_url_path(&self) -> PathBuf {
        self.mind_dir().join("llama.url")
    }

    pub fn llama_pid_path(&self) -> PathBuf {
        self.mind_dir().join("llama.pid")
    }

    pub fn guests_path(&self) -> PathBuf {
        self.root.join("guests.json")
    }

    pub fn self_path(&self) -> PathBuf {
        self.root.join("self.json")
    }

    pub fn boot_path(&self) -> PathBuf {
        self.root.join("booted")
    }

    pub fn audit_path(&self) -> PathBuf {
        self.root.join("audit.jsonl")
    }

    pub fn secrets_dir(&self) -> PathBuf {
        self.root.join("secrets")
    }

    pub fn frontier_key_path(&self) -> PathBuf {
        self.secrets_dir().join("frontier.key")
    }

    pub fn ensure_layout(&self) -> Result<(), StateError> {
        fs::create_dir_all(&self.root)?;
        fs::create_dir_all(self.vault_dir())?;
        fs::create_dir_all(self.owner_workspace_dir())?;
        fs::create_dir_all(self.workspace_dir())?;
        fs::create_dir_all(self.agents_dir())?;
        fs::create_dir_all(self.secrets_dir())?;
        fs::create_dir_all(self.mind_dir())?;
        if !self.cwd_path().exists() {
            if let Some(parent) = self.cwd_path().parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(self.cwd_path(), b"")?;
        }
        Ok(())
    }

    pub fn load_cwd(&self) -> Result<String, StateError> {
        if !self.cwd_path().exists() {
            return Ok(String::new());
        }
        Ok(fs::read_to_string(self.cwd_path())?.trim().to_string())
    }

    pub fn save_cwd(&self, cwd: &str) -> Result<(), StateError> {
        fs::write(self.cwd_path(), cwd)?;
        Ok(())
    }

    pub fn load_config(&self) -> Result<Config, StateError> {
        if !self.config_path().exists() {
            return Err(StateError::NotInitialized);
        }
        Ok(serde_json::from_str(&fs::read_to_string(
            self.config_path(),
        )?)?)
    }

    pub fn save_config(&self, config: &Config) -> Result<(), StateError> {
        fs::write(self.config_path(), serde_json::to_vec_pretty(config)?)?;
        Ok(())
    }

    pub fn load_guests(&self) -> Result<Vec<GuestRecord>, StateError> {
        if !self.guests_path().exists() {
            return Ok(Vec::new());
        }
        Ok(serde_json::from_str(&fs::read_to_string(
            self.guests_path(),
        )?)?)
    }

    pub fn save_guests(&self, guests: &[GuestRecord]) -> Result<(), StateError> {
        fs::write(self.guests_path(), serde_json::to_vec_pretty(guests)?)?;
        Ok(())
    }

    pub fn is_booted(&self) -> bool {
        self.boot_path().exists()
    }

    pub fn mark_booted(&self) -> Result<(), StateError> {
        fs::write(self.boot_path(), b"booted\n")?;
        Ok(())
    }
}

pub fn write_private(path: &Path, contents: &str) -> Result<(), StateError> {
    fs::write(path, contents)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}
