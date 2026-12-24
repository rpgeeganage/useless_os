use crate::bundle::{self, parse_signing_key, parse_verifying_key, Bundle};
use crate::context::RequestContext;
use crate::gate::{self, GateError, Request};
use crate::state::{write_private, Config, Home, StateError};
use ed25519_dalek::SigningKey;
use rand::rngs::OsRng;
use std::fs;
use std::path::{Path, PathBuf};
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
    pub context: RequestContext,
}

impl Runtime {
    pub fn new(home: impl Into<PathBuf>, trusted_dir: impl Into<PathBuf>) -> Self {
        Self::from_home(Home::new(home), trusted_dir)
    }

    pub fn from_home(home: Home, trusted_dir: impl Into<PathBuf>) -> Self {
        let context = if let Some(name) = home.guest.clone() {
            RequestContext::new(
                crate::context::Origin::Guest,
                crate::context::Actor::Guest(name),
            )
        } else {
            RequestContext::direct()
        };
        Self {
            home,
            trusted_dir: trusted_dir.into(),
            context,
        }
    }

    pub fn for_request(&self, context: RequestContext) -> Self {
        Self {
            home: self.home.clone(),
            trusted_dir: self.trusted_dir.clone(),
            context,
        }
    }

    pub fn context(&self) -> &RequestContext {
        &self.context
    }

    pub fn remote_mind(&self) -> bool {
        self.context.remote_mind()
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
        let observation = crate::eval::Observation::boot(self);
        let result = self.boot_inner();
        if let Some(observation) = observation {
            observation.finish_boot(self, &result);
        }
        result
    }

    fn boot_inner(&self) -> Result<String, RuntimeError> {
        self.home.ensure_layout()?;
        let config = self.home.load_config()?;
        let verifying_key = parse_verifying_key(&config.owner_pub)?;
        let (prepared, recovery) =
            crate::generation::prepare_boot(&self.home, &config.trusted_dir, &verifying_key)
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
        let (bundle, install_from) = if recovery.rollback_reason.is_some() {
            let restored = crate::generation::restore_previous_bundle(&self.home, &verifying_key)
                .map_err(RuntimeError::Message)?;
            let previous = self.home.root.join("generations/previous");
            let current = self.home.root.join("generations/current");
            let install_from = if previous.join("bundle.sig").exists() {
                previous
            } else {
                current
            };
            (restored, install_from)
        } else {
            let (staged, staging) =
                crate::generation::stage_verified(&self.home, &config.trusted_dir, &verifying_key)
                    .map_err(RuntimeError::Message)?;
            (staged, staging)
        };
        gate::install_vault(&self.home, &bundle, &install_from)?;
        if recovery.rollback_reason.is_none() {
            crate::generation::remember_active(&self.home, &bundle, &install_from)
                .map_err(RuntimeError::Message)?;
        }
        let _ = crate::approval::invalidate_restart(&self.home);
        crate::secret::clear(&self.home);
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
        if self.home.root.join("health.fail").exists() {
            return Err(RuntimeError::Message(
                "candidate pack failed the health probe".into(),
            ));
        }
        ensure_driver_ready(&self.home, &trusted)?;
        let (staged, staging) =
            crate::generation::stage_verified(&self.home, &config.trusted_dir, &verifying_key)
                .map_err(RuntimeError::Message)?;
        if staged.prompt_hash != vault.prompt_hash
            || staged.policy_hash != vault.policy_hash
            || staged.skills_hash != vault.skills_hash
        {
            return Err(RuntimeError::Message(
                "prompt, policy, or skills changed; boot is required".into(),
            ));
        }
        ensure_driver_ready(&self.home, &staged)?;
        backup_vault(&self.home)?;
        if let Err(err) = gate::install_llm(&self.home, &staged, &staging) {
            let _ = restore_vault_backup(&self.home);
            return Err(err.into());
        }
        fs::write(
            self.home.vault_dir().join("bundle.hash"),
            &staged.bundle_hash,
        )?;
        if self.execute("self.read", None, None).is_err() {
            let _ = restore_vault_backup(&self.home);
            return Err(RuntimeError::Message(
                "candidate pack failed the disposable task".into(),
            ));
        }
        crate::generation::remember_active(&self.home, &staged, &staging)
            .map_err(RuntimeError::Message)?;
        crate::model::refresh_from_provider(&self.home);
        Ok(format!(
            "updated {} {}",
            staged.llm.driver, staged.model_hash
        ))
    }

    pub fn intend(&self, utterance: &str) -> Result<String, RuntimeError> {
        crate::owner::turn(self, utterance)
    }

    pub fn turn(&self, utterance: &str, history: &[String]) -> Result<String, RuntimeError> {
        if matches!(self.context.origin, crate::context::Origin::Direct) {
            let scoped = self.for_request(crate::context::RequestContext::new(
                crate::context::Origin::OwnerChat,
                self.context.actor.clone(),
            ));
            return scoped.turn(utterance, history);
        }
        let observation = crate::eval::Observation::turn(self);
        let result = crate::agent::turn(self, utterance, history);
        if let Some(observation) = observation {
            observation.finish_turn(&result);
        }
        result
    }

    pub fn execute(
        &self,
        action: &str,
        target: Option<&str>,
        text: Option<&str>,
    ) -> Result<String, RuntimeError> {
        let bundle = self.current_bundle()?;
        let mut context = self.context.clone();
        context.request_id = format!("req-{}", hex::encode(rand::random::<[u8; 8]>()));
        let observation =
            crate::eval::Observation::action(self, &bundle, action, &context.request_id);
        let workspace = crate::caller::current_caller().or_else(|| match &context.actor {
            crate::context::Actor::Named(id) => Some(id.clone()),
            _ => None,
        });
        let mut decision = None;
        let result = crate::caller::with_workspace(workspace, || {
            crate::caller::with_request(Some(context.request_id.clone()), || {
                crate::caller::with_origin(context.origin, || {
                    gate::execute_with_decision(
                        &self.home,
                        &bundle,
                        Request {
                            action,
                            target,
                            text,
                        },
                        &context,
                        &mut decision,
                    )
                })
            })
        });
        if let Some(observation) = observation {
            observation.finish_action(&result, decision);
        }
        result.map_err(RuntimeError::from)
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
                .or_else(|_| {
                    serde_json::from_str(&policy_raw)
                        .map_err(|err| RuntimeError::Message(err.to_string()))
                })
                .map_err(|err| match err {
                    RuntimeError::Message(message) => RuntimeError::Message(message),
                    other => other,
                })?;
            let signed = gate::load_vault_bundle(&self.home)?.policy;
            bundle.policy = parsed.clamp_guest(&signed);
            bundle.policy_raw = serde_json::to_string(&bundle.policy)?;
            if bundle.policy.actions.is_empty() {
                return Err(RuntimeError::Message(
                    "guest has no effective actions".into(),
                ));
            }
            if !bundle.policy.allows_driver(&bundle.llm.driver) {
                return Err(RuntimeError::Message(
                    "guest policy excludes the active driver".into(),
                ));
            }
        }
        Ok(bundle)
    }

    pub fn guest_serve(&self, name: &str) -> Result<String, RuntimeError> {
        crate::guest::serve(self, name)
    }

    pub fn pending_preview(&self) -> Result<String, RuntimeError> {
        let pending = crate::approval::inspect(&self.home).map_err(RuntimeError::Message)?;
        Ok(serde_json::to_string_pretty(&pending)?)
    }

    pub fn reject_pending(&self, id: &str) -> Result<String, RuntimeError> {
        let pending = crate::approval::refuse(&self.home, id).map_err(RuntimeError::Message)?;
        Ok(format!("rejected {}", pending.id))
    }

    pub fn approve_pending(&self, id: &str) -> Result<String, RuntimeError> {
        if !matches!(self.context.origin, crate::context::Origin::Direct) {
            return Err(RuntimeError::Message(
                "package approval is a local operator command".into(),
            ));
        }
        let bundle = self.current_bundle()?;
        let preview = crate::approval::inspect(&self.home).map_err(RuntimeError::Message)?;
        let archive = if self.home.root.join("pkg.stub").exists() {
            "stub"
        } else {
            "Debian"
        };
        if preview.archive != archive {
            return Err(RuntimeError::Message(
                "pending package source changed".into(),
            ));
        }
        let claimed = crate::approval::claim(
            &self.home,
            id,
            "owner",
            &preview.version,
            &bundle.policy_hash,
        )
        .map_err(RuntimeError::Message)?;
        self.execute("pkg.install", Some(&claimed.package), None)
    }
}

fn restore_vault_backup(home: &Home) -> Result<(), RuntimeError> {
    let previous = home.root.join("vault.prev");
    if !previous.join("bundle.hash").exists() && !previous.join("llm.json").exists() {
        return Ok(());
    }
    let vault = home.vault_dir();
    if vault.exists() {
        fs::remove_dir_all(&vault)?;
    }
    copy_dir(&previous, &vault)?;
    Ok(())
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
    if bundle.llm.driver == "openai" && !bundle.policy.allows_driver("openai") {
        return Err(RuntimeError::Message(
            "remote inference is not allowed by policy".into(),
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
