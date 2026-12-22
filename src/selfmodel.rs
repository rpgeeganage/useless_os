use crate::state::GuestRecord;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SelfModel {
    pub device: String,
    pub booted: bool,
    pub prompt_hash: String,
    pub policy_hash: String,
    pub bundle_hash: String,
    pub llm_driver: String,
    pub llm_model: String,
    pub llm_model_hash: String,
    pub skills_hash: String,
    pub frontier_ready: bool,
    pub rights: Vec<String>,
    pub guests: Vec<GuestRecord>,
    pub health: String,
    #[serde(default)]
    pub owner_alive: bool,
    #[serde(default)]
    pub model_resident: bool,
    #[serde(default)]
    pub history_turns: usize,
}
