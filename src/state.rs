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
}

#[derive(Debug, Clone)]
pub struct Home {
    pub root: PathBuf,
}

impl Home {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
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
        self.root.join("workspace")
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

    pub fn ensure_layout(&self) -> Result<(), StateError> {
        fs::create_dir_all(&self.root)?;
        fs::create_dir_all(self.vault_dir())?;
        fs::create_dir_all(self.workspace_dir())?;
        Ok(())
    }

    pub fn load_config(&self) -> Result<Config, StateError> {
        if !self.config_path().exists() {
            return Err(StateError::NotInitialized);
        }
        Ok(serde_json::from_str(&fs::read_to_string(self.config_path())?)?)
    }

    pub fn save_config(&self, config: &Config) -> Result<(), StateError> {
        fs::write(self.config_path(), serde_json::to_vec_pretty(config)?)?;
        Ok(())
    }

    pub fn load_guests(&self) -> Result<Vec<GuestRecord>, StateError> {
        if !self.guests_path().exists() {
            return Ok(Vec::new());
        }
        Ok(serde_json::from_str(&fs::read_to_string(self.guests_path())?)?)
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
