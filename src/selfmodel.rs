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
    #[serde(default)]
    pub disk_free_bytes: u64,
    #[serde(default)]
    pub devices: Vec<String>,
    #[serde(default)]
    pub world_facts: usize,
    #[serde(default)]
    pub reminders_open: usize,
    #[serde(default)]
    pub watch_guest: String,
    #[serde(default)]
    pub capacity_tier: String,
    #[serde(default)]
    pub capacity_notice: String,
    #[serde(default)]
    pub memory_count: usize,
}
