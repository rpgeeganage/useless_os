use crate::bundle::{self, Bundle};
use crate::state::Home;
use ed25519_dalek::VerifyingKey;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Recovery {
    pub attempted_generation: String,
    pub active_generation: String,
    pub health: String,
    pub rollback_reason: Option<String>,
    pub data_compatible: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct Selector {
    current: String,
    previous: Option<String>,
    last_failed: Option<String>,
}

pub fn recovery_path(home: &Home) -> PathBuf {
    home.mind_dir().join("recovery.json")
}

pub fn last_recovery(home: &Home) -> Option<Recovery> {
    fs::read_to_string(recovery_path(home))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
}

pub fn generations_dir(home: &Home) -> PathBuf {
    home.root.join("generations")
}

pub fn prepare_boot(
    home: &Home,
    trusted_dir: &Path,
    verifying_key: &VerifyingKey,
) -> Result<(Option<Bundle>, Recovery), String> {
    home.ensure_layout().map_err(|err| err.to_string())?;
    fs::create_dir_all(generations_dir(home)).map_err(|err| err.to_string())?;
    let selector = load_selector(home);
    let previous_hash = selector
        .previous
        .clone()
        .or_else(|| {
            if selector.current.is_empty() {
                None
            } else {
                Some(selector.current.clone())
            }
        })
        .or_else(|| current_vault_hash(home));

    if !data_compatible(home) {
        let recovery = Recovery {
            attempted_generation: attempted_label(trusted_dir),
            active_generation: previous_hash.clone().unwrap_or_else(|| "none".into()),
            health: "stopped".into(),
            rollback_reason: Some("incompatible_state".into()),
            data_compatible: false,
        };
        save_recovery(home, &recovery)?;
        return Ok((None, recovery));
    }

    if home.root.join("disk.full").exists() {
        return recover_or_stop(
            home,
            verifying_key,
            previous_hash,
            attempted_label(trusted_dir),
            "disk space failed",
        );
    }

    let staged = generations_dir(home).join("staged");
    if staged.exists() {
        fs::remove_dir_all(&staged).map_err(|err| err.to_string())?;
    }
    if let Err(reason) = stage_copy(trusted_dir, &staged) {
        return recover_or_stop(
            home,
            verifying_key,
            previous_hash,
            attempted_label(trusted_dir),
            &reason,
        );
    }

    match bundle::load_verified(&staged, verifying_key) {
        Ok(bundle) => {
            if selector.last_failed.as_deref() == Some(bundle.bundle_hash.as_str())
                && previous_is_safe(home, verifying_key, previous_hash.as_deref())
            {
                return recover_or_stop(
                    home,
                    verifying_key,
                    previous_hash,
                    bundle.bundle_hash,
                    "failed generation skipped",
                );
            }
            if home.root.join("health.fail").exists() {
                mark_failed(home, &bundle.bundle_hash)?;
                return recover_or_stop(
                    home,
                    verifying_key,
                    previous_hash,
                    bundle.bundle_hash,
                    "health check failed",
                );
            }
            let recovery = Recovery {
                attempted_generation: bundle.bundle_hash.clone(),
                active_generation: bundle.bundle_hash.clone(),
                health: "ready".into(),
                rollback_reason: None,
                data_compatible: true,
            };
            save_recovery(home, &recovery)?;
            Ok((Some(bundle), recovery))
        }
        Err(err) => {
            let selector = load_selector(home);
            if selector.current.is_empty() && current_vault_hash(home).is_none() {
                return Err(err.to_string());
            }
            let reason = match err {
                bundle::BundleError::Missing(_) => "staged copy failed",
                bundle::BundleError::MissingSignature | bundle::BundleError::BadSignature => {
                    "signature failed"
                }
                _ => "staged copy failed",
            };
            recover_or_stop(
                home,
                verifying_key,
                previous_hash,
                attempted_label(trusted_dir),
                reason,
            )
        }
    }
}

pub fn stage_verified(
    home: &Home,
    trusted_dir: &Path,
    verifying_key: &VerifyingKey,
) -> Result<(Bundle, PathBuf), String> {
    let staging = generations_dir(home).join("staging");
    if staging.exists() {
        fs::remove_dir_all(&staging).map_err(|err| err.to_string())?;
    }
    copy_dir(trusted_dir, &staging)?;
    if home.fault("stage.fail") || std::env::var_os("USELESS_STAGE_FAIL").is_some() {
        return Err("staging interrupted".into());
    }
    let bundle = bundle::load_verified(&staging, verifying_key).map_err(|err| err.to_string())?;
    Ok((bundle, staging))
}

pub fn remember_active(home: &Home, bundle: &Bundle, trusted_dir: &Path) -> Result<(), String> {
    let mut selector = load_selector(home);
    if !selector.current.is_empty() && selector.current != bundle.bundle_hash {
        let previous_dir = generations_dir(home).join("previous");
        if previous_dir.exists() {
            fs::remove_dir_all(&previous_dir).map_err(|err| err.to_string())?;
        }
        let current_dir = generations_dir(home).join("current");
        if current_dir.exists() {
            copy_dir(&current_dir, &previous_dir)?;
        }
        selector.previous = Some(selector.current.clone());
    }
    let current_dir = generations_dir(home).join("current");
    if current_dir.exists() {
        fs::remove_dir_all(&current_dir).map_err(|err| err.to_string())?;
    }
    let staging = generations_dir(home).join("staging");
    if staging.join("bundle.sig").exists() {
        copy_dir(&staging, &current_dir)?;
    } else {
        copy_dir(trusted_dir, &current_dir)?;
    }
    selector.current = bundle.bundle_hash.clone();
    if selector.last_failed.as_deref() == Some(bundle.bundle_hash.as_str()) {
        selector.last_failed = None;
    }
    save_selector(home, &selector)?;
    Ok(())
}

pub fn restore_previous_bundle(
    home: &Home,
    verifying_key: &VerifyingKey,
) -> Result<Bundle, String> {
    let previous = generations_dir(home).join("previous");
    let current = generations_dir(home).join("current");
    for dir in [previous, current] {
        if dir.join("bundle.sig").exists() {
            if let Ok(bundle) = bundle::load_verified(&dir, verifying_key) {
                return Ok(bundle);
            }
        }
    }
    Err("no safe generation".into())
}

fn recover_or_stop(
    home: &Home,
    verifying_key: &VerifyingKey,
    previous_hash: Option<String>,
    attempted: String,
    reason: &str,
) -> Result<(Option<Bundle>, Recovery), String> {
    match restore_previous_bundle(home, verifying_key) {
        Ok(bundle) => {
            let recovery = Recovery {
                attempted_generation: attempted,
                active_generation: bundle.bundle_hash.clone(),
                health: "ready".into(),
                rollback_reason: Some(reason.into()),
                data_compatible: true,
            };
            save_recovery(home, &recovery)?;
            Ok((Some(bundle), recovery))
        }
        Err(_) => {
            let selector = load_selector(home);
            if selector.current.is_empty() && current_vault_hash(home).is_none() {
                return Err(reason.into());
            }
            let recovery = Recovery {
                attempted_generation: attempted,
                active_generation: previous_hash.unwrap_or_else(|| "none".into()),
                health: "stopped".into(),
                rollback_reason: Some("no safe generation".into()),
                data_compatible: true,
            };
            save_recovery(home, &recovery)?;
            Ok((None, recovery))
        }
    }
}

fn previous_is_safe(home: &Home, verifying_key: &VerifyingKey, previous: Option<&str>) -> bool {
    previous.is_some() && restore_previous_bundle(home, verifying_key).is_ok()
}

fn mark_failed(home: &Home, hash: &str) -> Result<(), String> {
    let mut selector = load_selector(home);
    selector.last_failed = Some(hash.into());
    save_selector(home, &selector)
}

fn data_compatible(home: &Home) -> bool {
    !home.root.join("state.incompatible").exists()
}

fn attempted_label(trusted_dir: &Path) -> String {
    bundle::load_unsigned(trusted_dir)
        .map(|bundle| bundle.bundle_hash)
        .unwrap_or_else(|_| "untrusted".into())
}

fn current_vault_hash(home: &Home) -> Option<String> {
    fs::read_to_string(home.vault_dir().join("bundle.hash"))
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn stage_copy(from: &Path, to: &Path) -> Result<(), String> {
    if !from.join("prompt.md").exists()
        || !from.join("policy.json").exists()
        || !from.join("llm.json").exists()
    {
        return Err("staged copy failed".into());
    }
    copy_dir(from, to)
}

fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    fs::create_dir_all(to).map_err(|err| err.to_string())?;
    for entry in fs::read_dir(from).map_err(|err| err.to_string())? {
        let entry = entry.map_err(|err| err.to_string())?;
        let dest = to.join(entry.file_name());
        if entry.file_type().map_err(|err| err.to_string())?.is_dir() {
            copy_dir(&entry.path(), &dest)?;
        } else {
            fs::copy(entry.path(), dest).map_err(|err| err.to_string())?;
        }
    }
    Ok(())
}

fn selector_path(home: &Home) -> PathBuf {
    generations_dir(home).join("selector.json")
}

fn load_selector(home: &Home) -> Selector {
    fs::read_to_string(selector_path(home))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save_selector(home: &Home, selector: &Selector) -> Result<(), String> {
    fs::create_dir_all(generations_dir(home)).map_err(|err| err.to_string())?;
    fs::write(
        selector_path(home),
        serde_json::to_vec_pretty(selector).map_err(|err| err.to_string())?,
    )
    .map_err(|err| err.to_string())
}

fn save_recovery(home: &Home, recovery: &Recovery) -> Result<(), String> {
    home.ensure_layout().map_err(|err| err.to_string())?;
    fs::write(
        recovery_path(home),
        serde_json::to_vec_pretty(recovery).map_err(|err| err.to_string())?,
    )
    .map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundle::sign_dir;
    use crate::llm::hash_file;
    use ed25519_dalek::SigningKey;
    use rand::rngs::OsRng;
    use std::fs;

    fn write_bundle(dir: &Path, prompt: &str) {
        fs::create_dir_all(dir.join("models")).unwrap();
        fs::create_dir_all(dir.join("skills/help")).unwrap();
        fs::write(dir.join("prompt.md"), prompt).unwrap();
        fs::write(
            dir.join("skills/help/SKILL.md"),
            "---\nname: help\ndescription: Help.\n---\n\nAsk the body.\n",
        )
        .unwrap();
        fs::write(dir.join("models/stub.weights"), "useless-stub-model-v1\n").unwrap();
        let model_hash = hash_file(&dir.join("models/stub.weights")).unwrap();
        fs::write(
            dir.join("llm.json"),
            format!(
                r#"{{
          "version": 1,
          "driver": "stub",
          "model": {{
            "name": "useless-stub",
            "file": "models/stub.weights",
            "sha256": "{model_hash}"
          }}
        }}"#
            ),
        )
        .unwrap();
        fs::write(
            dir.join("policy.json"),
            r#"{
          "version": 1,
          "filesystem": { "read": ["workspace"], "write": ["workspace"] },
          "network": { "default": "deny", "allow": [] },
          "guests": { "max": 1 },
          "llm": { "drivers": ["stub"] },
          "actions": ["self.read", "health.read"]
        }"#,
        )
        .unwrap();
    }

    fn fixture() -> (PathBuf, Home, SigningKey, PathBuf) {
        let root = std::env::temp_dir().join(format!(
            "useless-f20-{}-{}",
            std::process::id(),
            hex::encode(rand::random::<[u8; 4]>())
        ));
        let _ = fs::remove_dir_all(&root);
        let trusted = root.join("trusted");
        write_bundle(&trusted, "generation one\n");
        let key = SigningKey::generate(&mut OsRng);
        sign_dir(&trusted, &key).unwrap();
        let home = Home::new(root.join("var"));
        home.ensure_layout().unwrap();
        fs::write(root.join("var/keep.txt"), "same").unwrap();
        (root, home, key, trusted)
    }

    fn activate_first(home: &Home, key: &SigningKey, trusted: &Path) -> Bundle {
        let (bundle, recovery) = prepare_boot(home, trusted, &key.verifying_key()).unwrap();
        let bundle = bundle.expect("first generation");
        assert_eq!(recovery.health, "ready");
        remember_active(home, &bundle, trusted).unwrap();
        bundle
    }

    #[test]
    fn f20_failed_activation_keeps_previous() {
        let (root, home, key, trusted) = fixture();
        let first = activate_first(&home, &key, &trusted);

        fs::remove_file(trusted.join("prompt.md")).unwrap();
        let (_, staged) = prepare_boot(&home, &trusted, &key.verifying_key()).unwrap();
        assert_eq!(staged.active_generation, first.bundle_hash);
        assert_eq!(
            staged.rollback_reason.as_deref(),
            Some("staged copy failed")
        );
        write_bundle(&trusted, "generation one\n");
        sign_dir(&trusted, &key).unwrap();

        fs::write(trusted.join("prompt.md"), "tampered\n").unwrap();
        let (_, signature) = prepare_boot(&home, &trusted, &key.verifying_key()).unwrap();
        assert_eq!(signature.active_generation, first.bundle_hash);
        assert_eq!(
            signature.rollback_reason.as_deref(),
            Some("signature failed")
        );
        write_bundle(&trusted, "generation two\n");
        sign_dir(&trusted, &key).unwrap();

        fs::write(home.root.join("disk.full"), "1").unwrap();
        let (_, disk) = prepare_boot(&home, &trusted, &key.verifying_key()).unwrap();
        assert_eq!(disk.active_generation, first.bundle_hash);
        assert_eq!(disk.rollback_reason.as_deref(), Some("disk space failed"));
        fs::remove_file(home.root.join("disk.full")).unwrap();

        fs::write(home.root.join("health.fail"), "1").unwrap();
        let (_, health) = prepare_boot(&home, &trusted, &key.verifying_key()).unwrap();
        assert_eq!(health.active_generation, first.bundle_hash);
        assert_eq!(
            health.rollback_reason.as_deref(),
            Some("health check failed")
        );
        fs::remove_file(home.root.join("health.fail")).unwrap();

        let (_, skipped) = prepare_boot(&home, &trusted, &key.verifying_key()).unwrap();
        assert_eq!(skipped.active_generation, first.bundle_hash);
        assert_eq!(
            skipped.rollback_reason.as_deref(),
            Some("failed generation skipped")
        );

        fs::write(home.root.join("state.incompatible"), "1").unwrap();
        let (_, incompatible) = prepare_boot(&home, &trusted, &key.verifying_key()).unwrap();
        assert_eq!(
            incompatible.rollback_reason.as_deref(),
            Some("incompatible_state")
        );
        fs::remove_file(home.root.join("state.incompatible")).unwrap();

        fs::remove_dir_all(generations_dir(&home).join("current")).unwrap();
        fs::remove_dir_all(generations_dir(&home).join("previous")).ok();
        fs::write(trusted.join("bundle.sig"), "00").unwrap();
        let (bundle, stopped) = prepare_boot(&home, &trusted, &key.verifying_key()).unwrap();
        assert!(bundle.is_none());
        assert_eq!(stopped.health, "stopped");
        assert_eq!(
            fs::read_to_string(root.join("var/keep.txt")).unwrap(),
            "same"
        );
        let _ = fs::remove_dir_all(root);
    }
}
