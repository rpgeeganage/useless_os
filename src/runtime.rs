use crate::bundle::{self, parse_signing_key, parse_verifying_key, Bundle};
use crate::gate::{self, GateError, Request};
use crate::state::{write_private, Config, Home, StateError};
use ed25519_dalek::SigningKey;
use rand::rngs::OsRng;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum RuntimeError {
    #[error(transparent)]
    Bundle(#[from] bundle::BundleError),
    #[error(transparent)]
    State(#[from] StateError),
    #[error(transparent)]
    Gate(#[from] GateError),
    #[error(transparent)]
    Llm(#[from] crate::llm::LlmError),
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Message(String),
}

#[derive(Clone)]
pub struct Runtime {
    pub home: Home,
    pub trusted_dir: PathBuf,
    pub(crate) remote_mind: Arc<AtomicBool>,
}

impl Runtime {
    pub fn new(home: impl Into<PathBuf>, trusted_dir: impl Into<PathBuf>) -> Self {
        Self::from_home(Home::new(home), trusted_dir)
    }

    pub fn from_home(home: Home, trusted_dir: impl Into<PathBuf>) -> Self {
        Self {
            home,
            trusted_dir: trusted_dir.into(),
            remote_mind: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn set_remote_mind(&self, on: bool) {
        self.remote_mind.store(on, Ordering::SeqCst);
    }

    pub fn remote_mind(&self) -> bool {
        self.remote_mind.load(Ordering::SeqCst) || crate::caller::remote_mind()
    }

    pub fn init(&self) -> Result<String, RuntimeError> {
        self.home.ensure_layout()?;
        if self.home.config_path().exists() {
            return Err(RuntimeError::Message(
                "device is already initialized".into(),
            ));
        }
        let signing_key = SigningKey::generate(&mut OsRng);
        write_private(
            &self.home.owner_key_path(),
            &hex::encode(signing_key.to_bytes()),
        )?;
        let trusted = absolutize(&self.trusted_dir)?;
        bundle::sign_dir(&trusted, &signing_key)?;
        self.home.save_config(&Config {
            trusted_dir: trusted,
            owner_pub: hex::encode(signing_key.verifying_key().to_bytes()),
        })?;
        Ok("initialized".into())
    }

    pub fn sign(&self) -> Result<String, RuntimeError> {
        let config = self.home.load_config()?;
        let signing_key = parse_signing_key(&fs::read_to_string(self.home.owner_key_path())?)?;
        let bundle = bundle::sign_dir(&config.trusted_dir, &signing_key)?;
        Ok(format!("signed {}", bundle.bundle_hash))
    }

    pub fn boot(&self) -> Result<String, RuntimeError> {
        self.home.ensure_layout()?;
        let config = self.home.load_config()?;
        let verifying_key = parse_verifying_key(&config.owner_pub)?;
        let (prepared, recovery) = crate::generation::prepare_boot(
            &self.home,
            &config.trusted_dir,
            &verifying_key,
        )
        .map_err(RuntimeError::Message)?;
        let Some(bundle) = prepared else {
            return Err(RuntimeError::Message(format!(
                "safe stop: {}",
                recovery
                    .rollback_reason
                    .unwrap_or_else(|| "no safe generation".into())
            )));
        };
        ensure_driver_ready(&self.home, &bundle)?;
        backup_vault(&self.home)?;
        let install_from = if recovery.rollback_reason.is_some() {
            crate::generation::restore_previous_bundle(&self.home, &verifying_key)
                .map_err(RuntimeError::Message)?;
            let previous = self.home.root.join("generations/previous");
            let current = self.home.root.join("generations/current");
            if previous.join("bundle.sig").exists() {
                previous
            } else {
                current
            }
        } else {
            config.trusted_dir.clone()
        };
        let bundle = if recovery.rollback_reason.is_some() {
            crate::generation::restore_previous_bundle(&self.home, &verifying_key)
                .map_err(RuntimeError::Message)?
        } else {
            bundle
        };
        gate::install_vault(&self.home, &bundle, &install_from)?;
        if recovery.rollback_reason.is_none() {
            crate::generation::remember_active(&self.home, &bundle, &config.trusted_dir)
                .map_err(RuntimeError::Message)?;
        }
        self.home.mark_booted()?;
        let _ = crate::journal::rotate_boot(&self.home);
        let capacity = crate::capacity::remember(&self.home);
        let _ = crate::crypt::boot_unlock(&self.home);
        let _ = self.execute("self.read", None, None);
        let prefix = if recovery.rollback_reason.is_some() {
            format!(
                "recovered {} ({})",
                bundle.bundle_hash,
                recovery.rollback_reason.clone().unwrap_or_default()
            )
        } else {
            format!("booted {}", bundle.bundle_hash)
        };
        if capacity.limited.is_empty() {
            Ok(prefix)
        } else {
            Ok(format!("{prefix}\n{}", capacity.notice))
        }
    }

    pub fn llm_status(&self) -> Result<String, RuntimeError> {
        let bundle = self.current_bundle()?;
        Ok(serde_json::to_string_pretty(&crate::llm::LlmState {
            driver: bundle.llm.driver,
            model: bundle.llm.model.name,
            model_hash: bundle.model_hash,
            manifest_hash: bundle.llm_hash,
        })?)
    }

    pub fn llm_update(&self) -> Result<String, RuntimeError> {
        let vault = self.current_bundle()?;
        let config = self.home.load_config()?;
        let verifying_key = parse_verifying_key(&config.owner_pub)?;
        let trusted = bundle::load_verified(&config.trusted_dir, &verifying_key)?;
        if trusted.prompt_hash != vault.prompt_hash
            || trusted.policy_hash != vault.policy_hash
            || trusted.skills_hash != vault.skills_hash
        {
            return Err(RuntimeError::Message(
                "prompt, policy, or skills changed; boot is required".into(),
            ));
        }
        ensure_driver_ready(&self.home, &trusted)?;
        gate::install_llm(&self.home, &trusted, &config.trusted_dir)?;
        fs::write(
            self.home.vault_dir().join("bundle.hash"),
            &trusted.bundle_hash,
        )?;
        Ok(format!(
            "updated {} {}",
            trusted.llm.driver, trusted.model_hash
        ))
    }

    pub fn intend(&self, utterance: &str) -> Result<String, RuntimeError> {
        crate::owner::turn(self, utterance)
    }

    pub fn turn(&self, utterance: &str, history: &[String]) -> Result<String, RuntimeError> {
        crate::agent::turn(self, utterance, history)
    }

    pub fn execute(
        &self,
        action: &str,
        target: Option<&str>,
        text: Option<&str>,
    ) -> Result<String, RuntimeError> {
        let bundle = self.current_bundle()?;
        Ok(gate::execute(
            &self.home,
            &bundle,
            Request {
                action,
                target,
                text,
            },
            self.remote_mind(),
        )?)
    }

    pub fn current_bundle(&self) -> Result<Bundle, RuntimeError> {
        self.home.load_config()?;
        if !self.home.is_booted() {
            return Err(RuntimeError::State(StateError::NotBooted));
        }
        let mut bundle = gate::load_vault_bundle(&self.home)?;
        if let Some(name) = &self.home.guest {
            let dir = self.home.agent_dir(name);
            bundle.prompt = fs::read_to_string(dir.join("prompt.md"))?;
            let policy_raw = fs::read_to_string(dir.join("policy.json"))?;
            let parsed = crate::policy::Policy::parse(&policy_raw)
                .or_else(|_| serde_json::from_str(&policy_raw).map_err(|err| RuntimeError::Message(err.to_string())))
                .map_err(|err| match err {
                    RuntimeError::Message(message) => RuntimeError::Message(message),
                    other => other,
                })?;
            let signed = gate::load_vault_bundle(&self.home)?.policy;
            bundle.policy = parsed.clamp_guest(&signed);
            bundle.policy_raw = serde_json::to_string(&bundle.policy)?;
        }
        Ok(bundle)
    }

    pub fn guest_serve(&self, name: &str) -> Result<String, RuntimeError> {
        crate::guest::serve(self, name)
    }
}

fn backup_vault(home: &Home) -> Result<(), RuntimeError> {
    let vault = home.vault_dir();
    if !vault.join("bundle.hash").exists() {
        return Ok(());
    }
    let previous = home.root.join("vault.prev");
    if previous.exists() {
        fs::remove_dir_all(&previous)?;
    }
    copy_dir(&vault, &previous)?;
    Ok(())
}

fn copy_dir(from: &Path, to: &Path) -> Result<(), RuntimeError> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let dest = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &dest)?;
        } else {
            fs::copy(entry.path(), dest)?;
        }
    }
    Ok(())
}

fn ensure_driver_ready(_home: &Home, bundle: &Bundle) -> Result<(), RuntimeError> {
    crate::llm::driver_by_name(&bundle.llm.driver)?;
    if bundle.llm.driver == "llama.cpp" {
        crate::llm::llama_binary()?;
    }
    if bundle.llm.driver == "openai" {
        return Err(RuntimeError::Message(
            "frontier is an enhancement; the signed mind must stay local".into(),
        ));
    }
    Ok(())
}

fn absolutize(path: &Path) -> Result<PathBuf, RuntimeError> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        Ok(std::env::current_dir()?.join(path))
    }
}
