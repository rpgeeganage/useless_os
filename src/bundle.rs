use crate::llm::{self, LlmManifest};
use crate::policy::Policy;
use crate::skills::{self, SkillPack};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum BundleError {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("trusted source is missing {0}")]
    Missing(&'static str),
    #[error("bundle signature is missing")]
    MissingSignature,
    #[error("bundle signature is invalid")]
    BadSignature,
    #[error("owner key is invalid")]
    BadKey,
    #[error(transparent)]
    Policy(#[from] crate::policy::PolicyError),
    #[error(transparent)]
    Llm(#[from] crate::llm::LlmError),
    #[error(transparent)]
    Skill(#[from] crate::skills::SkillError),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone)]
pub struct Bundle {
    pub prompt: String,
    pub policy: Policy,
    pub policy_raw: String,
    pub llm: LlmManifest,
    pub llm_raw: String,
    pub skills: SkillPack,
    pub prompt_hash: String,
    pub policy_hash: String,
    pub llm_hash: String,
    pub skills_hash: String,
    pub model_hash: String,
    pub bundle_hash: String,
}

pub fn trusted_paths(dir: &Path) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
    (
        dir.join("prompt.md"),
        dir.join("policy.json"),
        dir.join("llm.json"),
        dir.join("bundle.sig"),
    )
}

pub fn load_unsigned(dir: &Path) -> Result<Bundle, BundleError> {
    let (prompt_path, policy_path, llm_path, _) = trusted_paths(dir);
    if !prompt_path.exists() {
        return Err(BundleError::Missing("prompt.md"));
    }
    if !policy_path.exists() {
        return Err(BundleError::Missing("policy.json"));
    }
    if !llm_path.exists() {
        return Err(BundleError::Missing("llm.json"));
    }
    let prompt = fs::read_to_string(prompt_path)?;
    let policy_raw = fs::read_to_string(policy_path)?;
    let llm_raw = fs::read_to_string(llm_path)?;
    let policy = Policy::parse(&policy_raw)?;
    let llm = llm::parse_manifest(&llm_raw)?;
    if !policy.allows_driver(&llm.driver) {
        return Err(BundleError::Llm(crate::llm::LlmError::DriverDenied(
            llm.driver.clone(),
        )));
    }
    let model_hash = if llm::remote_driver(&llm.driver) {
        "remote".into()
    } else if llm::core_driver(&llm.driver) {
        "none".into()
    } else {
        llm::verify_model(dir, &llm)?;
        llm.model.sha256.to_lowercase()
    };
    let skills = skills::load_pack(dir)?;
    Ok(finish(
        prompt, policy, policy_raw, llm, llm_raw, skills, model_hash,
    ))
}

pub fn load_verified(dir: &Path, verifying_key: &VerifyingKey) -> Result<Bundle, BundleError> {
    let bundle = load_unsigned(dir)?;
    let (_, _, _, sig_path) = trusted_paths(dir);
    if !sig_path.exists() {
        return Err(BundleError::MissingSignature);
    }
    let sig_hex = fs::read_to_string(sig_path)?;
    let sig_bytes = hex::decode(sig_hex.trim()).map_err(|_| BundleError::BadSignature)?;
    let signature = Signature::from_slice(&sig_bytes).map_err(|_| BundleError::BadSignature)?;
    verifying_key
        .verify(bundle.bundle_hash.as_bytes(), &signature)
        .map_err(|_| BundleError::BadSignature)?;
    Ok(bundle)
}

pub fn sign_dir(dir: &Path, signing_key: &SigningKey) -> Result<Bundle, BundleError> {
    let bundle = load_unsigned(dir)?;
    let signature = signing_key.sign(bundle.bundle_hash.as_bytes());
    let (_, _, _, sig_path) = trusted_paths(dir);
    fs::write(sig_path, hex::encode(signature.to_bytes()))?;
    Ok(bundle)
}

pub fn hash_bytes(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn finish(
    prompt: String,
    policy: Policy,
    policy_raw: String,
    llm: LlmManifest,
    llm_raw: String,
    skills: SkillPack,
    model_hash: String,
) -> Bundle {
    let prompt_hash = hash_bytes(prompt.as_bytes());
    let policy_hash = hash_bytes(policy_raw.as_bytes());
    let llm_hash = hash_bytes(llm_raw.as_bytes());
    let skills_hash = skills.hash.clone();
    let mut hasher = Sha256::new();
    hasher.update(prompt.as_bytes());
    hasher.update([0]);
    hasher.update(policy_raw.as_bytes());
    hasher.update([0]);
    hasher.update(llm_raw.as_bytes());
    hasher.update([0]);
    hasher.update(&skills.blob);
    let bundle_hash = hex::encode(hasher.finalize());
    Bundle {
        prompt,
        policy,
        policy_raw,
        llm,
        llm_raw,
        skills,
        prompt_hash,
        policy_hash,
        llm_hash,
        skills_hash,
        model_hash,
        bundle_hash,
    }
}

pub fn parse_verifying_key(hex_key: &str) -> Result<VerifyingKey, BundleError> {
    let bytes = hex::decode(hex_key.trim()).map_err(|_| BundleError::BadKey)?;
    let array: [u8; 32] = bytes.try_into().map_err(|_| BundleError::BadKey)?;
    VerifyingKey::from_bytes(&array).map_err(|_| BundleError::BadKey)
}

pub fn parse_signing_key(hex_key: &str) -> Result<SigningKey, BundleError> {
    let bytes = hex::decode(hex_key.trim()).map_err(|_| BundleError::BadKey)?;
    let array: [u8; 32] = bytes.try_into().map_err(|_| BundleError::BadKey)?;
    Ok(SigningKey::from_bytes(&array))
}
