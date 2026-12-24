use crate::bundle::Bundle;
use crate::policy::Policy;
use crate::state::Home;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProviderConfig {
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub endpoint: String,
    #[serde(default)]
    pub model: String,
    #[serde(default = "default_timeout")]
    pub timeout_s: u64,
    #[serde(default = "default_key_required")]
    pub key_required: bool,
}

fn default_timeout() -> u64 {
    60
}

fn default_key_required() -> bool {
    true
}

impl Default for ProviderConfig {
    fn default() -> Self {
        Self {
            mode: String::new(),
            endpoint: String::new(),
            model: String::new(),
            timeout_s: 60,
            key_required: true,
        }
    }
}

pub fn path(home: &Home) -> PathBuf {
    home.root.join("provider.json")
}

pub fn load(home: &Home) -> ProviderConfig {
    fs::read_to_string(path(home))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub fn save(home: &Home, config: &ProviderConfig) -> Result<(), String> {
    crate::state::write_private(
        &path(home),
        &serde_json::to_string_pretty(config).map_err(|err| err.to_string())?,
    )
    .map_err(|err| err.to_string())
}

pub fn signed_mode(driver: &str) -> &'static str {
    match driver {
        "none" => "core",
        "llama.cpp" => "local",
        "openai" => "remote",
        "stub" => "stub",
        _ => "unknown",
    }
}

pub fn active_mode(home: &Home, bundle: &Bundle) -> String {
    let config = load(home);
    match config.mode.as_str() {
        "remote" if bundle.policy.allows_driver("openai") => "remote".into(),
        "core" => "core".into(),
        "stub" if bundle.llm.driver == "stub" => "stub".into(),
        "local" if bundle.llm.driver == "llama.cpp" => "local".into(),
        _ => signed_mode(&bundle.llm.driver).into(),
    }
}

pub fn endpoint(home: &Home, _bundle: &Bundle) -> String {
    let config = load(home);
    if !config.endpoint.trim().is_empty() {
        return config.endpoint.trim().trim_end_matches('/').to_string();
    }
    if let Ok(value) = std::env::var("USELESS_FRONTIER_URL") {
        if !value.trim().is_empty() {
            return value.trim().trim_end_matches('/').to_string();
        }
    }
    String::new()
}

pub fn model_name(home: &Home, bundle: &Bundle) -> String {
    let config = load(home);
    if !config.model.trim().is_empty() {
        return config.model.trim().to_string();
    }
    if bundle.llm.driver == "openai" && !bundle.llm.model.name.trim().is_empty() {
        return bundle.llm.model.name.clone();
    }
    std::env::var("USELESS_FRONTIER_MODEL").unwrap_or_default()
}

pub fn timeout_s(home: &Home) -> u64 {
    load(home).timeout_s.max(1)
}

pub fn key_required(home: &Home) -> bool {
    let config = load(home);
    if path(home).exists() {
        config.key_required
    } else {
        true
    }
}

pub fn host_of(endpoint: &str) -> Option<String> {
    let trimmed = endpoint.trim();
    let without = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))?;
    let host = without.split('/').next().unwrap_or("");
    let host = host.split('@').next_back().unwrap_or(host);
    let host = host.split(':').next().unwrap_or(host);
    if host.is_empty() {
        None
    } else {
        Some(host.to_ascii_lowercase())
    }
}

pub fn is_loopback(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

pub fn network_allows(policy: &Policy, endpoint: &str) -> bool {
    let Some(host) = host_of(endpoint) else {
        return false;
    };
    if is_loopback(&host) {
        return true;
    }
    policy.allows_host(&host)
}

pub fn key_present(home: &Home) -> bool {
    crate::llm::frontier_key(Some(home)).is_some()
}

pub fn remote_ready(home: &Home, bundle: &Bundle) -> Result<(), String> {
    if !bundle.policy.allows_driver("openai") {
        return Err("remote inference is not allowed by policy".into());
    }
    let endpoint = endpoint(home, bundle);
    if endpoint.is_empty() {
        return Err("provider endpoint is not configured".into());
    }
    if model_name(home, bundle).is_empty() {
        return Err("provider model is not configured".into());
    }
    if !network_allows(&bundle.policy, &endpoint) {
        return Err("provider endpoint is denied by network policy".into());
    }
    let host = host_of(&endpoint).unwrap_or_default();
    if key_required(home) && !key_present(home) && !is_loopback(&host) {
        return Err("provider key is not configured".into());
    }
    if key_required(home) && !key_present(home) && is_loopback(&host) {
        return Ok(());
    }
    Ok(())
}

pub fn status(home: &Home, bundle: &Bundle) -> Value {
    let mode = active_mode(home, bundle);
    let endpoint = endpoint(home, bundle);
    let model = if mode == "remote" {
        model_name(home, bundle)
    } else if mode == "core" {
        "none".into()
    } else {
        bundle.llm.model.name.clone()
    };
    let reasoning = match mode.as_str() {
        "core" => json!({"available": false, "reason": "inference_unavailable"}),
        "remote" => match remote_ready(home, bundle) {
            Ok(()) => json!({"available": true, "reason": "configured"}),
            Err(reason) => json!({"available": false, "reason": reason}),
        },
        "stub" => json!({"available": true, "reason": "stub"}),
        _ => json!({"available": crate::model::usable(home), "reason": crate::model::reason(home)}),
    };
    json!({
        "schema": 1,
        "mode": mode,
        "signed_driver": bundle.llm.driver,
        "endpoint": endpoint,
        "model": model,
        "key_configured": key_present(home),
        "key_required": key_required(home),
        "timeout_s": timeout_s(home),
        "reasoning": reasoning,
        "direct_actions": bundle.policy.actions,
        "device": "ready"
    })
}

pub fn configure(home: &Home, bundle: &Bundle, text: Option<&str>) -> Result<String, String> {
    let spec: Value = serde_json::from_str(text.unwrap_or("{}")).map_err(|err| err.to_string())?;
    if spec.get("key").is_some() || spec.get("api_key").is_some() || spec.get("secret").is_some() {
        return Err("provider key must be captured with secret.ask".into());
    }
    let mut config = load(home);
    if let Some(mode) = spec.get("mode").and_then(|value| value.as_str()) {
        if !matches!(mode, "core" | "local" | "remote" | "stub") {
            return Err("mode must be core, local, stub, or remote".into());
        }
        if mode == "remote" && !bundle.policy.allows_driver("openai") {
            return Err("remote inference is not allowed by policy".into());
        }
        if mode == "local" && bundle.llm.driver != "llama.cpp" {
            return Err("local mode requires a signed local pack".into());
        }
        if mode == "stub" && bundle.llm.driver != "stub" {
            return Err("stub mode is a host test driver, not Core".into());
        }
        config.mode = mode.into();
    }
    if let Some(endpoint) = spec.get("endpoint").and_then(|value| value.as_str()) {
        let endpoint = endpoint.trim();
        if !endpoint.is_empty() {
            if host_of(endpoint).is_none() {
                return Err("endpoint must be an http or https URL".into());
            }
            if !network_allows(&bundle.policy, endpoint) {
                return Err("provider endpoint is denied by network policy".into());
            }
            config.endpoint = endpoint.trim_end_matches('/').into();
        }
    }
    if let Some(model) = spec.get("model").and_then(|value| value.as_str()) {
        if !model.trim().is_empty() {
            config.model = model.trim().into();
        }
    }
    if let Some(timeout) = spec.get("timeout_s").and_then(|value| value.as_u64()) {
        config.timeout_s = timeout.max(1);
    }
    if let Some(required) = spec.get("key_required").and_then(|value| value.as_bool()) {
        config.key_required = required;
    }
    if config.mode.is_empty() {
        config.mode = if config.endpoint.is_empty() {
            signed_mode(&bundle.llm.driver).into()
        } else {
            "remote".into()
        };
    }
    if config.mode == "remote" && config.endpoint.trim().is_empty() {
        return Err("endpoint is required".into());
    }
    if config.mode == "remote" && config.model.trim().is_empty() {
        return Err("model name is required".into());
    }
    save(home, &config)?;
    Ok(status(home, bundle).to_string())
}

pub fn probe(home: &Home, bundle: &Bundle) -> Result<String, String> {
    remote_ready(home, bundle)?;
    let reply = crate::llm::openai_complete_with(
        home,
        "Reply with the single word ready.",
        "probe",
        timeout_s(home),
        &endpoint(home, bundle),
        &model_name(home, bundle),
    )
    .map_err(|err| err.to_string())?;
    Ok(json!({
        "ok": true,
        "reply": reply,
        "endpoint": endpoint(home, bundle),
        "model": model_name(home, bundle)
    })
    .to_string())
}
