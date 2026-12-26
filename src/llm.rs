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
    512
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
pub struct OpenAiDriver;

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
        if system.contains("USELESS_AGENT") {
            return Ok(stub_intent(user));
        }
        let weights = fs::read_to_string(model_path).unwrap_or_default();
        Ok(format!(
            "stub-driver\nmodel:{}\nsystem:{}\nuser:{user}",
            weights.lines().next().unwrap_or("empty"),
            system.lines().next().unwrap_or("")
        ))
    }
}

fn stub_intent(user: &str) -> String {
    if let Some(result) = user.split("BODY_RESULT").nth(1) {
        let text = result
            .lines()
            .take_while(|line| !line.starts_with("Continue."))
            .collect::<Vec<_>>()
            .join("\n");
        return format!(
            r#"{{"action":"reply","text":"{}"}}"#,
            text.trim()
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('\n', "\\n")
        );
    }
    let current = user.rsplit("Current user prompt:\n").next().unwrap_or(user);
    format!(
        r#"{{"action":"reply","text":"stub heard: {}"}}"#,
        current.replace('"', "'")
    )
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
        if let Some(url) = resident_url(model_path) {
            return llama_server_complete(&url, system, user, runtime);
        }
        let binary = llama_binary()?;
        let output_file = llama_output_path();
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
            .arg("--output-file")
            .arg(&output_file)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()?;
        let file_text = fs::read_to_string(&output_file).unwrap_or_default();
        let _ = fs::remove_file(&output_file);
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            return Err(LlmError::Runtime(format!(
                "llama.cpp driver failed: {}",
                err.trim()
            )));
        }
        let text = extract_llama_reply(&file_text, &String::from_utf8_lossy(&output.stdout), user);
        if text.is_empty() {
            return Err(LlmError::Runtime(
                "llama.cpp driver returned no text".into(),
            ));
        }
        Ok(text)
    }
}

fn llama_output_path() -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("useless-llama-{}-{nanos}.txt", std::process::id()))
}

fn extract_llama_reply(output_file: &str, stdout: &str, user: &str) -> String {
    if let Some(reply) = assistant_reply(output_file) {
        return reply;
    }
    clean_llama_output(stdout, user)
}

fn assistant_reply(text: &str) -> Option<String> {
    let marker = "\nAssistant:\n";
    let index = text.rfind(marker)?;
    let reply = text[index + marker.len()..].trim();
    if reply.is_empty() {
        None
    } else {
        Some(reply.to_string())
    }
}

fn clean_llama_output(stdout: &str, user: &str) -> String {
    let mut text = stdout.replace("\r\n", "\n");
    if let Some(index) = text.rfind("Exiting...") {
        text.truncate(index);
    }
    let text = text.trim();
    if let Some(index) = text.rfind("\n> ") {
        return strip_echoed_prompt(&text[index + 3..], user);
    }
    if let Some(rest) = text.strip_prefix("> ") {
        return strip_echoed_prompt(rest, user);
    }
    text.to_string()
}

fn strip_echoed_prompt(after_marker: &str, user: &str) -> String {
    let user = user.trim();
    if let Some(rest) = after_marker.strip_prefix(user) {
        return rest.trim().to_string();
    }
    if let Some((first, remainder)) = user.split_once('\n') {
        if let Some(rest) = after_marker.strip_prefix(first) {
            let rest = rest.trim_start_matches('\n');
            let remainder = remainder.trim_start_matches('\n');
            if let Some(reply) = rest.strip_prefix(remainder) {
                return reply.trim().to_string();
            }
        }
    }
    after_marker.trim().to_string()
}

impl LlmDriver for OpenAiDriver {
    fn name(&self) -> &'static str {
        "openai"
    }

    fn complete(
        &self,
        _model_path: &Path,
        system: &str,
        user: &str,
        runtime: &LlmRuntime,
    ) -> Result<String, LlmError> {
        openai_complete(_model_path, system, user, runtime)
    }
}

pub fn registered_drivers() -> [&'static str; 4] {
    ["stub", "llama.cpp", "openai", "none"]
}

pub fn driver_by_name(name: &str) -> Result<Box<dyn LlmDriver>, LlmError> {
    match name {
        "stub" => Ok(Box::new(StubDriver)),
        "llama.cpp" => Ok(Box::new(LlamaCppDriver)),
        "openai" => Ok(Box::new(OpenAiDriver)),
        "none" => Ok(Box::new(NoneDriver)),
        other => Err(LlmError::UnknownDriver(other.to_string())),
    }
}

pub struct NoneDriver;

impl LlmDriver for NoneDriver {
    fn name(&self) -> &'static str {
        "none"
    }

    fn complete(
        &self,
        _model_path: &Path,
        _system: &str,
        _user: &str,
        _runtime: &LlmRuntime,
    ) -> Result<String, LlmError> {
        Err(LlmError::Runtime("inference_unavailable".into()))
    }
}

pub fn frontier_configured() -> bool {
    frontier_key(None).is_some()
}

pub fn frontier_ready(home: &crate::state::Home) -> bool {
    frontier_key(Some(home)).is_some()
}

pub fn frontier_key(home: Option<&crate::state::Home>) -> Option<String> {
    if let Ok(value) = std::env::var("USELESS_FRONTIER_KEY") {
        if !value.trim().is_empty() {
            return Some(value);
        }
    }
    let home = home?;
    let path = home.frontier_key_path();
    let value = fs::read_to_string(path).ok()?;
    let value = value.trim().to_string();
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}

pub fn remote_driver(name: &str) -> bool {
    name == "openai"
}

pub fn core_driver(name: &str) -> bool {
    name == "none"
}

pub fn weightless_driver(name: &str) -> bool {
    remote_driver(name) || core_driver(name)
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
    if remote_driver(&manifest.driver) {
        if manifest.model.sha256 != "remote" && !manifest.model.sha256.is_empty() {
            return Err(LlmError::Invalid(
                "remote driver model sha256 must be remote".into(),
            ));
        }
    } else if core_driver(&manifest.driver) {
        if manifest.model.sha256 != "none" && !manifest.model.sha256.is_empty() {
            return Err(LlmError::Invalid(
                "core driver model sha256 must be none".into(),
            ));
        }
    } else if manifest.model.sha256.len() != 64
        || !manifest
            .model
            .sha256
            .chars()
            .all(|ch| ch.is_ascii_hexdigit())
    {
        return Err(LlmError::Invalid("model sha256 is invalid".into()));
    } else {
        confined_model_path(Path::new("."), &manifest.model.file)?;
    }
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
    if weightless_driver(&manifest.driver) {
        return Ok(root.to_path_buf());
    }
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
    if let Some(cached) = read_hash_cache(path) {
        return Ok(cached);
    }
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
    let hash = hex::encode(hasher.finalize());
    write_hash_cache(path, &hash);
    Ok(hash)
}

fn hash_stamp(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    let modified = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some(format!("{}:{modified}", meta.len()))
}

pub fn forget_hash_cache(path: &Path) {
    let _ = fs::remove_file(hash_cache_path(path));
}

fn hash_cache_path(path: &Path) -> PathBuf {
    let mut cache = path.as_os_str().to_os_string();
    cache.push(".sha256");
    PathBuf::from(cache)
}

fn read_hash_cache(path: &Path) -> Option<String> {
    let stamp = hash_stamp(path)?;
    let raw = fs::read_to_string(hash_cache_path(path)).ok()?;
    let mut lines = raw.lines();
    let cached_stamp = lines.next()?;
    let hash = lines.next()?.trim();
    if cached_stamp == stamp && hash.len() == 64 && hash.chars().all(|ch| ch.is_ascii_hexdigit()) {
        Some(hash.to_string())
    } else {
        None
    }
}

fn write_hash_cache(path: &Path, hash: &str) {
    if let Some(stamp) = hash_stamp(path) {
        let _ = fs::write(hash_cache_path(path), format!("{stamp}\n{hash}\n"));
    }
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

pub fn llama_server_binary() -> Result<PathBuf, LlmError> {
    if let Ok(path) = std::env::var("USELESS_LLAMA_SERVER") {
        let path = PathBuf::from(path);
        if path.exists() {
            return Ok(path);
        }
        return Err(LlmError::Runtime(
            "llama.cpp server binary is not installed".into(),
        ));
    }
    for candidate in [
        "/usr/lib/useless/bin/llama-server",
        "/usr/local/bin/llama-server",
        "llama-server",
    ] {
        let path = PathBuf::from(candidate);
        if candidate == "llama-server" {
            if which("llama-server") {
                return Ok(path);
            }
        } else if path.exists() {
            return Ok(path);
        }
    }
    Err(LlmError::Runtime(
        "llama.cpp server binary is not installed".into(),
    ))
}

pub fn start_resident_model(
    runtime: &crate::runtime::Runtime,
) -> Result<Option<std::process::Child>, LlmError> {
    let bundle = runtime
        .current_bundle()
        .map_err(|err| LlmError::Runtime(err.to_string()))?;
    if bundle.llm.driver != "llama.cpp" {
        return Ok(None);
    }
    let binary = llama_server_binary()?;
    let model = verify_model(&runtime.home.vault_dir(), &bundle.llm)?;
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    drop(listener);
    let child = Command::new(binary)
        .arg("-m")
        .arg(&model)
        .arg("-c")
        .arg(bundle.llm.runtime.context.to_string())
        .arg("-t")
        .arg(bundle.llm.runtime.threads.to_string())
        .arg("--host")
        .arg("127.0.0.1")
        .arg("--port")
        .arg(port.to_string())
        .arg("--jinja")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    fs::write(runtime.home.llama_pid_path(), format!("{}\n", child.id()))?;
    let url = format!("http://127.0.0.1:{port}");
    for _ in 0..360 {
        if llama_health(&url) {
            fs::write(runtime.home.llama_url_path(), format!("{url}\n"))?;
            return Ok(Some(child));
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    let mut child = child;
    let _ = child.kill();
    let _ = child.wait();
    let _ = fs::remove_file(runtime.home.llama_pid_path());
    let _ = fs::remove_file(runtime.home.llama_url_path());
    Err(LlmError::Runtime(
        "llama.cpp server did not become ready".into(),
    ))
}

pub fn stop_resident_model(home: &crate::state::Home) {
    crate::model::shutdown(home);
}

pub fn llama_health(base: &str) -> bool {
    llama_health_inner(base)
}

fn resident_url(model_path: &Path) -> Option<String> {
    if let Ok(url) = std::env::var("USELESS_LLAMA_URL") {
        if !url.trim().is_empty() {
            return Some(url);
        }
    }
    let home = model_path.parent()?.parent()?.parent()?;
    let raw = fs::read_to_string(home.join("mind").join("llama.url")).ok()?;
    let url = raw.trim();
    if url.is_empty() {
        None
    } else {
        Some(url.to_string())
    }
}

fn llama_health_inner(base: &str) -> bool {
    Command::new("curl")
        .arg("-fsS")
        .arg("--max-time")
        .arg("2")
        .arg(format!("{}/health", base.trim_end_matches('/')))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn llama_server_complete(
    base: &str,
    system: &str,
    user: &str,
    runtime: &LlmRuntime,
) -> Result<String, LlmError> {
    let endpoint = format!("{}/v1/chat/completions", base.trim_end_matches('/'));
    let body = serde_json::json!({
        "temperature": 0.2,
        "max_tokens": runtime.max_tokens,
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user}
        ]
    });
    let output = Command::new("curl")
        .arg("-sS")
        .arg("--fail")
        .arg("--max-time")
        .arg("180")
        .arg("-H")
        .arg("Content-Type: application/json")
        .arg("-d")
        .arg(body.to_string())
        .arg(endpoint)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()?;
    if !output.status.success() {
        return Err(LlmError::Runtime("llama.cpp server request failed".into()));
    }
    let parsed: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    let text = parsed["choices"][0]["message"]["content"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_string();
    if text.is_empty() {
        return Err(LlmError::Runtime(
            "llama.cpp server returned no text".into(),
        ));
    }
    Ok(text)
}

fn openai_complete(
    model_path: &Path,
    system: &str,
    user: &str,
    runtime: &LlmRuntime,
) -> Result<String, LlmError> {
    let home = model_path
        .parent()
        .map(crate::state::Home::new)
        .ok_or_else(|| LlmError::Runtime("provider home is missing".into()))?;
    let bundle = crate::bundle::load_unsigned(&home.vault_dir())
        .map_err(|err| LlmError::Runtime(err.to_string()))?;
    let _ = runtime;
    openai_complete_with(
        &home,
        system,
        user,
        crate::provider::timeout_s(&home),
        &crate::provider::endpoint(&home, &bundle),
        &crate::provider::model_name(&home, &bundle),
    )
}

pub fn openai_complete_with(
    home: &crate::state::Home,
    system: &str,
    user: &str,
    timeout_s: u64,
    base: &str,
    model: &str,
) -> Result<String, LlmError> {
    openai_formatted(home, system, user, timeout_s, base, model, false)
}

pub(crate) fn openai_formatted(
    home: &crate::state::Home,
    system: &str,
    user: &str,
    timeout_s: u64,
    base: &str,
    model: &str,
    json: bool,
) -> Result<String, LlmError> {
    if base.trim().is_empty() {
        return Err(LlmError::Runtime(
            "provider endpoint is not configured".into(),
        ));
    }
    if model.trim().is_empty() {
        return Err(LlmError::Runtime("provider model is not configured".into()));
    }
    if let Ok(bundle) = crate::bundle::load_unsigned(&home.vault_dir()) {
        crate::provider::remote_ready(home, &bundle).map_err(LlmError::Runtime)?;
    }
    crate::provider::record_remote_call(home).map_err(LlmError::Runtime)?;
    let key = frontier_key(Some(home)).unwrap_or_default();
    let host = crate::provider::host_of(base).unwrap_or_default();
    if key.trim().is_empty()
        && crate::provider::key_required(home)
        && !crate::provider::is_loopback(&host)
    {
        return Err(LlmError::Runtime("provider key is not configured".into()));
    }
    let endpoint = format!("{}/chat/completions", base.trim_end_matches('/'));
    let mut body = serde_json::json!({
        "model": model,
        "temperature": if json {0.0} else {0.2},
        "max_tokens": if json {1536} else {512},
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user}
        ]
    });
    if json {
        body["response_format"] = serde_json::json!({"type":"json_object"});
    }
    let mut command = Command::new("curl");
    command
        .arg("-sS")
        .arg("--fail")
        .arg("--max-time")
        .arg(timeout_s.to_string())
        .arg("-H")
        .arg("Content-Type: application/json");
    if !key.trim().is_empty() {
        command
            .arg("-H")
            .arg(format!("Authorization: Bearer {key}"));
    }
    let output = command
        .arg("-d")
        .arg(body.to_string())
        .arg(endpoint)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()?;
    if !output.status.success() {
        return Err(LlmError::Runtime("frontier driver request failed".into()));
    }
    let parsed: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    let text = parsed["choices"][0]["message"]["content"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_string();
    if text.is_empty() {
        return Err(LlmError::Runtime("frontier driver returned no text".into()));
    }
    Ok(text)
}

fn which(name: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).any(|dir| dir.join(name).exists()))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::{assistant_reply, extract_llama_reply, hash_file};
    use std::fs;

    #[test]
    fn hash_file_notices_same_length_rewrite() {
        let path = std::env::temp_dir().join(format!(
            "useless-hash-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::write(&path, "useless-stub-model-v1\n").unwrap();
        let first = hash_file(&path).unwrap();
        fs::write(&path, "useless-stub-model-v2\n").unwrap();
        let second = hash_file(&path).unwrap();
        assert_ne!(first, second);
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(path.with_file_name(format!(
            "{}.sha256",
            path.file_name().unwrap().to_string_lossy()
        )));
    }

    #[test]
    fn assistant_reply_reads_llama_output_file() {
        let text = "User:\nhi\n\nBODY_RESULT\nhelp text\n\nAssistant:\n{\"action\":\"skill.read\",\"target\":\"help\"}\n";
        assert_eq!(
            assistant_reply(text).as_deref(),
            Some("{\"action\":\"skill.read\",\"target\":\"help\"}")
        );
    }

    #[test]
    fn extract_llama_reply_prefers_output_file_over_banner() {
        let file = "User:\nwhat can you do\n\nAssistant:\nI can manage files.\n";
        let stdout = "Loading model...\n> what can you do\nI can manage files.\nExiting...\n";
        assert_eq!(
            extract_llama_reply(file, stdout, "what can you do"),
            "I can manage files."
        );
    }
}
