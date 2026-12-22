use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum LlmError {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("trusted source is missing {0}")]
    Missing(&'static str),
    #[error("llm manifest is invalid: {0}")]
    Invalid(String),
    #[error("llm model hash does not match the signed manifest")]
    BadModelHash,
    #[error("llm driver {0} is not registered")]
    UnknownDriver(String),
    #[error("llm driver {0} is not allowed by policy")]
    DriverDenied(String),
    #[error("{0}")]
    Runtime(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmManifest {
    pub version: u32,
    pub driver: String,
    pub model: LlmModel,
    #[serde(default)]
    pub runtime: LlmRuntime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmModel {
    pub name: String,
    pub file: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmRuntime {
    #[serde(default = "default_context")]
    pub context: u32,
    #[serde(default = "default_max_tokens")]
    pub max_tokens: u32,
    #[serde(default = "default_threads")]
    pub threads: u32,
}

impl Default for LlmRuntime {
    fn default() -> Self {
        Self {
            context: default_context(),
            max_tokens: default_max_tokens(),
            threads: default_threads(),
        }
    }
}

fn default_context() -> u32 {
    2048
}
fn default_max_tokens() -> u32 {
    256
}
fn default_threads() -> u32 {
    4
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmState {
    pub driver: String,
    pub model: String,
    pub model_hash: String,
    pub manifest_hash: String,
}

pub trait LlmDriver: Send + Sync {
    fn name(&self) -> &'static str;
    fn complete(
        &self,
        model_path: &Path,
        system: &str,
        user: &str,
        runtime: &LlmRuntime,
    ) -> Result<String, LlmError>;
}

pub struct StubDriver;
pub struct LlamaCppDriver;

impl LlmDriver for StubDriver {
    fn name(&self) -> &'static str {
        "stub"
    }

    fn complete(
        &self,
        model_path: &Path,
        system: &str,
        user: &str,
        _runtime: &LlmRuntime,
    ) -> Result<String, LlmError> {
        let weights = fs::read_to_string(model_path).unwrap_or_default();
        Ok(format!(
            "stub-driver\nmodel:{}\nsystem:{}\nuser:{user}",
            weights.lines().next().unwrap_or("empty"),
            system.lines().next().unwrap_or("")
        ))
    }
}

impl LlmDriver for LlamaCppDriver {
    fn name(&self) -> &'static str {
        "llama.cpp"
    }

    fn complete(
        &self,
        model_path: &Path,
        system: &str,
        user: &str,
        runtime: &LlmRuntime,
    ) -> Result<String, LlmError> {
        let binary = llama_binary()?;
        let output = Command::new(&binary)
            .arg("-m")
            .arg(model_path)
            .arg("-c")
            .arg(runtime.context.to_string())
            .arg("-n")
            .arg(runtime.max_tokens.to_string())
            .arg("-t")
            .arg(runtime.threads.to_string())
            .arg("--temp")
            .arg("0.2")
            .arg("--system-prompt")
            .arg(system)
            .arg("-p")
            .arg(user)
            .arg("--single-turn")
            .arg("--no-display-prompt")
            .arg("--no-show-timings")
            .arg("--log-disable")
            .arg("--simple-io")
            .arg("--reasoning")
            .arg("off")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()?;
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            return Err(LlmError::Runtime(format!(
                "llama.cpp driver failed: {}",
                err.trim()
            )));
        }
        let text = clean_llama_output(&String::from_utf8_lossy(&output.stdout), user);
        if text.is_empty() {
            return Err(LlmError::Runtime("llama.cpp driver returned no text".into()));
        }
        Ok(text)
    }
}

fn clean_llama_output(stdout: &str, user: &str) -> String {
    let marker = format!("> {user}");
    if let Some(index) = stdout.rfind(&marker) {
        let rest = &stdout[index + marker.len()..];
        let reply = rest
            .split("Exiting...")
            .next()
            .unwrap_or(rest)
            .trim()
            .to_string();
        if !reply.is_empty() {
            return reply;
        }
    }
    stdout.trim().to_string()
}

pub fn registered_drivers() -> [&'static str; 2] {
    ["stub", "llama.cpp"]
}

pub fn driver_by_name(name: &str) -> Result<Box<dyn LlmDriver>, LlmError> {
    match name {
        "stub" => Ok(Box::new(StubDriver)),
        "llama.cpp" => Ok(Box::new(LlamaCppDriver)),
        other => Err(LlmError::UnknownDriver(other.to_string())),
    }
}

pub fn parse_manifest(raw: &str) -> Result<LlmManifest, LlmError> {
    let manifest: LlmManifest = serde_json::from_str(raw)?;
    if manifest.version != 1 {
        return Err(LlmError::Invalid("unsupported llm manifest version".into()));
    }
    if manifest.driver.trim().is_empty() {
        return Err(LlmError::Invalid("driver is required".into()));
    }
    if manifest.model.name.trim().is_empty() {
        return Err(LlmError::Invalid("model name is required".into()));
    }
    if manifest.model.sha256.len() != 64
        || !manifest.model.sha256.chars().all(|ch| ch.is_ascii_hexdigit())
    {
        return Err(LlmError::Invalid("model sha256 is invalid".into()));
    }
    confined_model_path(Path::new("."), &manifest.model.file)?;
    driver_by_name(&manifest.driver)?;
    Ok(manifest)
}

pub fn load_manifest(dir: &Path) -> Result<(LlmManifest, String), LlmError> {
    let path = dir.join("llm.json");
    if !path.exists() {
        return Err(LlmError::Missing("llm.json"));
    }
    let raw = fs::read_to_string(path)?;
    Ok((parse_manifest(&raw)?, raw))
}

pub fn confined_model_path(root: &Path, relative: &str) -> Result<PathBuf, LlmError> {
    crate::paths::confined_join(root, Path::new(relative))
        .map_err(|_| LlmError::Invalid("model path escapes the trusted source".into()))
}

pub fn verify_model(root: &Path, manifest: &LlmManifest) -> Result<PathBuf, LlmError> {
    let path = confined_model_path(root, &manifest.model.file)?;
    if !path.exists() {
        return Err(LlmError::Missing("model file"));
    }
    let actual = hash_file(&path)?;
    if actual != manifest.model.sha256.to_lowercase() {
        return Err(LlmError::BadModelHash);
    }
    Ok(path)
}

pub fn hash_file(path: &Path) -> Result<String, LlmError> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 1024 * 64];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex::encode(hasher.finalize()))
}

pub fn llama_binary() -> Result<PathBuf, LlmError> {
    if let Ok(path) = std::env::var("USELESS_LLAMA_BIN") {
        let path = PathBuf::from(path);
        if path.exists() {
            return Ok(path);
        }
        return Err(LlmError::Runtime(
            "llama.cpp driver binary is not installed".into(),
        ));
    }
    for candidate in [
        "/usr/lib/useless/bin/llama-cli",
        "/usr/local/bin/llama-cli",
        "llama-cli",
    ] {
        let path = PathBuf::from(candidate);
        if candidate == "llama-cli" {
            if which("llama-cli") {
                return Ok(path);
            }
        } else if path.exists() {
            return Ok(path);
        }
    }
    Err(LlmError::Runtime(
        "llama.cpp driver binary is not installed".into(),
    ))
}

fn which(name: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| {
            std::env::split_paths(&paths).any(|dir| dir.join(name).exists())
        })
        .unwrap_or(false)
}
