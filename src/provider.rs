use crate::bundle::Bundle;
use crate::policy::Policy;
use crate::state::Home;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;

thread_local! {
    static TURN_PIN: RefCell<Option<(PathBuf, ProviderConfig, u32)>> = const { RefCell::new(None) };
}

pub struct TurnPin;

impl Drop for TurnPin {
    fn drop(&mut self) {
        TURN_PIN.with(|slot| {
            let mut guard = slot.borrow_mut();
            if let Some((_, _, depth)) = guard.as_mut() {
                if *depth > 1 {
                    *depth -= 1;
                    return;
                }
            }
            *guard = None;
        });
    }
}

pub fn snapshot(home: &Home) -> ProviderConfig {
    load(home)
}

pub fn pin_turn(home: &Home) -> TurnPin {
    pin_snapshot(home, snapshot(home))
}

pub fn pin_snapshot(home: &Home, config: ProviderConfig) -> TurnPin {
    TURN_PIN.with(|slot| {
        let mut guard = slot.borrow_mut();
        if let Some((root, _, depth)) = guard.as_mut() {
            if root == &home.root {
                *depth += 1;
                return;
            }
        }
        *guard = Some((home.root.clone(), config, 1));
    });
    TurnPin
}

fn inference_config(home: &Home) -> ProviderConfig {
    TURN_PIN
        .with(|slot| {
            slot.borrow().as_ref().and_then(|(root, config, _)| {
                if root == &home.root {
                    Some(config.clone())
                } else {
                    None
                }
            })
        })
        .unwrap_or_else(|| load(home))
}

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

fn mode_from(config: &ProviderConfig, bundle: &Bundle) -> String {
    match config.mode.as_str() {
        "remote" if bundle.policy.allows_driver("openai") => "remote".into(),
        "core" => "core".into(),
        "stub" if bundle.llm.driver == "stub" => "stub".into(),
        "local" if bundle.llm.driver == "llama.cpp" => "local".into(),
        _ => signed_mode(&bundle.llm.driver).into(),
    }
}

pub fn active_mode(home: &Home, bundle: &Bundle) -> String {
    mode_from(&inference_config(home), bundle)
}

fn live_endpoint(config: &ProviderConfig) -> String {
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

fn live_model(config: &ProviderConfig, bundle: &Bundle) -> String {
    if !config.model.trim().is_empty() {
        return config.model.trim().to_string();
    }
    if bundle.llm.driver == "openai" && !bundle.llm.model.name.trim().is_empty() {
        return bundle.llm.model.name.clone();
    }
    std::env::var("USELESS_FRONTIER_MODEL").unwrap_or_default()
}

pub fn endpoint(home: &Home, _bundle: &Bundle) -> String {
    live_endpoint(&inference_config(home))
}

pub fn model_name(home: &Home, bundle: &Bundle) -> String {
    let config = inference_config(home);
    if !config.model.trim().is_empty() {
        return config.model.trim().to_string();
    }
    if bundle.llm.driver == "openai" && !bundle.llm.model.name.trim().is_empty() {
        return bundle.llm.model.name.clone();
    }
    std::env::var("USELESS_FRONTIER_MODEL").unwrap_or_default()
}

pub fn timeout_s(home: &Home) -> u64 {
    let configured = inference_config(home).timeout_s.max(1);
    if let Ok(bundle) = crate::bundle::load_unsigned(&home.vault_dir()) {
        if let Some(limit) = bundle.policy.llm.timeout_s {
            return configured.min(limit.max(1));
        }
    }
    configured
}

pub fn key_required(home: &Home) -> bool {
    let config = inference_config(home);
    if path(home).exists() || TURN_PIN.with(|slot| slot.borrow().is_some()) {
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
    policy_allows_remote(home, bundle, &endpoint, &model_name(home, bundle))?;
    if let Some(budget) = bundle.policy.llm.cost_budget {
        if remote_calls(home) >= budget {
            return Err("provider cost budget is exhausted".into());
        }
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

fn policy_allows_remote(
    _home: &Home,
    bundle: &Bundle,
    endpoint: &str,
    model: &str,
) -> Result<(), String> {
    if let Some(allowed) = bundle.policy.llm.remote_endpoint.as_deref() {
        if allowed.trim().trim_end_matches('/') != endpoint.trim().trim_end_matches('/') {
            return Err("provider endpoint is not the policy endpoint".into());
        }
    }
    if let Some(allowed) = bundle.policy.llm.remote_model.as_deref() {
        if allowed.trim() != model.trim() {
            return Err("provider model is not the policy model".into());
        }
    }
    if !bundle.policy.llm.input_classes.is_empty()
        && !bundle
            .policy
            .llm
            .input_classes
            .iter()
            .any(|item| item.eq_ignore_ascii_case("chat"))
    {
        return Err("policy does not allow chat input for remote inference".into());
    }
    Ok(())
}

fn usage_path(home: &Home) -> PathBuf {
    home.mind_dir().join("remote.usage")
}

pub fn remote_calls(home: &Home) -> u64 {
    fs::read_to_string(usage_path(home))
        .ok()
        .and_then(|raw| raw.trim().parse().ok())
        .unwrap_or(0)
}

pub fn record_remote_call(home: &Home) -> Result<(), String> {
    let next = remote_calls(home).saturating_add(1);
    crate::state::write_private(&usage_path(home), &next.to_string()).map_err(|err| err.to_string())
}

pub fn status(home: &Home, bundle: &Bundle) -> Value {
    let config = load(home);
    let mode = mode_from(&config, bundle);
    let endpoint = live_endpoint(&config);
    let model = if mode == "remote" {
        live_model(&config, bundle)
    } else if mode == "core" {
        "none".into()
    } else {
        bundle.llm.model.name.clone()
    };
    let reasoning = match mode.as_str() {
        "core" => json!({"available": false, "reason": "inference_unavailable"}),
        "remote" => match live_remote_ready(home, bundle, &config) {
            Ok(()) => json!({"available": true, "reason": "configured"}),
            Err(reason) => json!({"available": false, "reason": reason}),
        },
        "stub" => json!({"available": true, "reason": "stub"}),
        _ => json!({"available": crate::model::usable(home), "reason": crate::model::reason(home)}),
    };
    let mut timeout = config.timeout_s.max(1);
    if let Some(limit) = bundle.policy.llm.timeout_s {
        timeout = timeout.min(limit.max(1));
    }
    json!({
        "schema": 1,
        "mode": mode,
        "signed_driver": bundle.llm.driver,
        "endpoint": endpoint,
        "model": model,
        "remote_model": live_model(&config, bundle),
        "remote_allowed": bundle.policy.allows_driver("openai"),
        "key_configured": key_present(home),
        "key_required": if path(home).exists() { config.key_required } else { true },
        "timeout_s": timeout,
        "reasoning": reasoning,
        "direct_actions": bundle.policy.actions,
        "device": "ready"
    })
}

fn live_remote_ready(home: &Home, bundle: &Bundle, config: &ProviderConfig) -> Result<(), String> {
    if !bundle.policy.allows_driver("openai") {
        return Err("remote inference is not allowed by policy".into());
    }
    let endpoint = live_endpoint(config);
    if endpoint.is_empty() {
        return Err("provider endpoint is not configured".into());
    }
    let model = live_model(config, bundle);
    if model.is_empty() {
        return Err("provider model is not configured".into());
    }
    if !network_allows(&bundle.policy, &endpoint) {
        return Err("provider endpoint is denied by network policy".into());
    }
    policy_allows_remote(home, bundle, &endpoint, &model)?;
    if let Some(budget) = bundle.policy.llm.cost_budget {
        if remote_calls(home) >= budget {
            return Err("provider cost budget is exhausted".into());
        }
    }
    let host = host_of(&endpoint).unwrap_or_default();
    let required = if path(home).exists() {
        config.key_required
    } else {
        true
    };
    if required && !key_present(home) && !is_loopback(&host) {
        return Err("provider key is not configured".into());
    }
    Ok(())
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
            let model = spec
                .get("model")
                .and_then(|value| value.as_str())
                .unwrap_or(config.model.as_str());
            policy_allows_remote(home, bundle, endpoint, model)?;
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
    if config.mode == "remote" {
        policy_allows_remote(home, bundle, &config.endpoint, &config.model)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Home;

    #[test]
    fn turn_pin_keeps_the_original_provider() {
        let root = std::env::temp_dir().join(format!(
            "useless-pin-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let home = Home::new(&root);
        save(
            &home,
            &ProviderConfig {
                mode: "remote".into(),
                endpoint: "http://127.0.0.1:9/v1".into(),
                model: "first".into(),
                timeout_s: 4,
                key_required: false,
            },
        )
        .unwrap();
        let pin = pin_turn(&home);
        save(
            &home,
            &ProviderConfig {
                mode: "remote".into(),
                endpoint: "http://127.0.0.1:9/v1".into(),
                model: "second".into(),
                timeout_s: 4,
                key_required: false,
            },
        )
        .unwrap();
        assert_eq!(load(&home).model, "second");
        let bundle_model = inference_config(&home).model;
        assert_eq!(bundle_model, "first");
        drop(pin);
        assert_eq!(inference_config(&home).model, "second");
        let _ = fs::remove_dir_all(root);
    }
}
