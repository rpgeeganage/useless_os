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
    // Request-local selection. Clones passed to workers never mutate the device default.
    pub(crate) factory_isolation: crate::factory::Isolation,
}

impl Home {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            guest: None,
            factory_isolation: Default::default(),
        }
    }

    pub fn for_guest(root: impl Into<PathBuf>, name: impl Into<String>) -> Self {
        Self {
            root: root.into(),
            guest: Some(name.into()),
            factory_isolation: Default::default(),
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

    pub fn actor_root(id: &str) -> &'static str {
        let _ = id;
        "actors"
    }

    pub fn workspace_dir(&self) -> PathBuf {
        match &self.guest {
            Some(name) => self.root.join("workspace").join("agents").join(name),
            None => {
                if let Some(id) = crate::caller::workspace_actor() {
                    self.root.join(Self::actor_root(&id)).join(id)
                } else if matches!(
                    crate::caller::current_channel().as_str(),
                    "acp" | "a2a" | "a2c"
                ) {
                    let channel = crate::caller::current_channel();
                    if channel == "acp" {
                        self.root.join("actors").join("stdio")
                    } else {
                        self.root.join("actors").join(format!("operator-{channel}"))
                    }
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
                if crate::caller::workspace_actor().is_some()
                    || matches!(
                        crate::caller::current_channel().as_str(),
                        "acp" | "a2a" | "a2c"
                    )
                {
                    self.workspace_dir().join("cwd")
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
        crate::mind::scoped_history_path(self, &crate::mind::current_selector(self))
            .unwrap_or_else(|_| self.mind_dir().join("history.jsonl"))
    }

    pub fn owner_pid_path(&self) -> PathBuf {
        self.root.join("owner.pid")
    }

    pub fn owner_port_path(&self) -> PathBuf {
        self.root.join("owner.port")
    }

    pub fn owner_sock_path(&self) -> PathBuf {
        let preferred = self.root.join("o.sock");
        if preferred.as_os_str().len() <= 100 {
            return preferred;
        }
        let digest = format!("{:x}", {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            self.root.hash(&mut hasher);
            hasher.finish()
        });
        std::env::temp_dir().join(format!("uo-{digest}.sock"))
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
        write_atomic(&self.config_path(), &serde_json::to_string_pretty(config)?)?;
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

    pub fn fault(&self, name: &str) -> bool {
        self.root.join(name).exists()
    }

    pub fn fault_text(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.root.join(name))
            .ok()
            .map(|raw| raw.trim().to_string())
            .filter(|raw| !raw.is_empty())
    }

    pub fn now_ms(&self) -> u64 {
        if let Some(raw) = self.fault_text("clock.ms") {
            if let Ok(value) = raw.parse::<u64>() {
                return value;
            }
        }
        if let Ok(raw) = std::env::var("USELESS_CLOCK_MS") {
            if let Ok(value) = raw.parse::<u64>() {
                return value;
            }
        }
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }
}

pub fn write_private(path: &Path, contents: &str) -> Result<(), StateError> {
    write_atomic(path, contents)
}

pub fn write_atomic(path: &Path, contents: &str) -> Result<(), StateError> {
    write_atomic_bytes(path, contents.as_bytes())
}

pub fn write_atomic_bytes(path: &Path, contents: &[u8]) -> Result<(), StateError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("tmp-{}", hex::encode(rand::random::<[u8; 4]>())));
    {
        #[cfg(unix)]
        let mut file = {
            use std::os::unix::fs::OpenOptionsExt;
            fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&tmp)?
        };
        #[cfg(not(unix))]
        let mut file = fs::File::create(&tmp)?;
        use std::io::Write;
        file.write_all(contents)?;
        file.sync_all()?;
    }
    let injected = std::env::var_os("USELESS_ATOMIC_FAIL").is_some()
        || path.ancestors().any(|dir| dir.join("atomic.fail").exists());
    if injected {
        let _ = fs::remove_file(&tmp);
        return Err(StateError::Io(std::io::Error::other(
            "injected failure before replacement",
        )));
    }
    fs::rename(&tmp, path)?;
    Ok(())
}
