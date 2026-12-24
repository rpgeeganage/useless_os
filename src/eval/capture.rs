use super::{store, Result};
use crate::bundle::Bundle;
use crate::context::Origin;
use crate::gate::{Decision, GateError};
use crate::runtime::{Runtime, RuntimeError};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::sync::OnceLock;
use std::time::Instant;

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Copy, Clone)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    Action,
    Task,
    Turn,
    Boot,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Copy, Clone)]
#[serde(rename_all = "snake_case")]
pub(super) enum Outcome {
    Completed,
    Failed,
    Denied,
    ApprovalRequired,
    Unknown,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Copy, Clone)]
#[serde(rename_all = "snake_case")]
pub(super) enum Reason {
    MissingDeliverable,
    StaleDeliverable,
    EmptyDeliverable,
    FieldCheck,
    FactCheck,
    ReadRejected,
    Timeout,
    EffectUnknown,
    SafeStop,
    Other,
}

impl Reason {
    pub(super) fn from_job(job: &Value) -> Self {
        match job["reason"].as_str() {
            Some("missing deliverable") => Self::MissingDeliverable,
            Some("stale deliverable") => Self::StaleDeliverable,
            Some("empty deliverable") => Self::EmptyDeliverable,
            Some("field check failed") => Self::FieldCheck,
            Some("fact check failed") => Self::FactCheck,
            _ => Self::Other,
        }
    }

    fn from_error(error: &str) -> Self {
        if error.contains("deadline expired") || error.contains("timed out") {
            Self::Timeout
        } else if error.starts_with("safe stop:") {
            Self::SafeStop
        } else {
            Self::Other
        }
    }
}

#[derive(
    clap::ValueEnum, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Copy, Clone,
)]
#[serde(rename_all = "snake_case")]
pub enum Recovery {
    None,
    Succeeded,
    Failed,
}

// The same allowlist applies before writing and after reading. Never serialize
// arbitrary action names, error messages, job records, provider names or output.
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Event {
    schema: u8,
    pub id: String,
    pub trace: String,
    pub utc: i64,
    pub sample_percent: u8,
    pub runtime_version: String,
    pub bundle: Option<String>,
    pub mode: Option<String>,
    pub model: Option<String>,
    pub origin: Origin,
    pub kind: Kind,
    pub action: Option<String>,
    pub gate: Option<Decision>,
    pub outcome: Outcome,
    pub reason: Option<Reason>,
    pub expected: Option<bool>,
    pub delivered: Option<bool>,
    pub verified: Option<bool>,
    pub duration_ms: u64,
    pub process_cpu_us: Option<u64>,
    pub recovery: Option<Recovery>,
    pub intervention: Option<bool>,
    pub correction: Option<bool>,
}

fn known_action(action: &str) -> bool {
    static NAMES: OnceLock<BTreeSet<String>> = OnceLock::new();
    #[derive(Deserialize)]
    struct Names {
        actions: BTreeSet<String>,
    }
    NAMES
        .get_or_init(|| {
            serde_json::from_str::<Names>(include_str!("../../trusted/policy.json"))
                .map(|n| n.actions)
                .unwrap_or_default()
        })
        .contains(action)
}

pub(super) fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Event {
    pub fn validate(&self) -> Result<()> {
        if self.schema != 1
            || !valid_id(&self.id)
            || !valid_id(&self.trace)
            || self.model.as_deref().is_some_and(|s| !valid_id(s))
            || self.bundle.as_deref().is_some_and(|s| !valid_id(s))
            || self
                .action
                .as_deref()
                .is_some_and(|s| s != "other" && !known_action(s))
            || !matches!(
                self.mode.as_deref(),
                None | Some("core" | "remote" | "stub" | "local" | "unknown")
            )
            || self.runtime_version.len() > 40
            || !self
                .runtime_version
                .bytes()
                .all(|b| b.is_ascii_digit() || b == b'.')
        {
            return Err("invalid evaluation record".into());
        }
        Ok(())
    }

    pub fn needs_review(&self) -> bool {
        self.outcome != Outcome::Completed
            || self.verified == Some(false)
            || self.correction == Some(true)
            || self.recovery == Some(Recovery::Failed)
    }
}

pub(super) fn tag(salt: &[u8; 32], domain: &str, value: &str) -> String {
    let digest = Sha256::new()
        .chain_update(salt)
        .chain_update(domain)
        .chain_update([0])
        .chain_update(value.as_bytes())
        .finalize();
    hex::encode(&digest[..16])
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn cpu_us() -> Option<u64> {
    let mut time = std::mem::MaybeUninit::<libc::timespec>::uninit();
    // SAFETY: clock_gettime fills the provided timespec on success.
    let time = unsafe {
        if libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, time.as_mut_ptr()) != 0 {
            return None;
        }
        time.assume_init()
    };
    Some(time.tv_sec as u64 * 1_000_000 + time.tv_nsec as u64 / 1000)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn cpu_us() -> Option<u64> {
    None
}

pub(crate) struct Observation {
    owner: Option<String>,
    db: Connection,
    config: store::Settings,
    event: Event,
    start: Instant,
    cpu: Option<u64>,
}

fn warn() {
    use std::io::Write;
    let _ = writeln!(
        std::io::stderr().lock(),
        "evaluation unavailable, observation skipped"
    );
}

impl Observation {
    fn begin(runtime: &Runtime, kind: Kind, origin: Origin, key: &str) -> Option<Self> {
        if runtime.home.guest.is_some() || origin == Origin::Guest {
            return None;
        }
        let db = store::open(&runtime.home, false)
            .map_err(|_| warn())
            .ok()??;
        let config = store::settings(&db).map_err(|_| warn()).ok()?;
        if !config.enabled {
            return None;
        }
        let trace = tag(&config.salt, "trace", key);
        if u32::from_str_radix(&trace[..8], 16).ok()? % 100 >= u32::from(config.sample) {
            return None;
        }
        // Only trusted runtime context may establish ownership. Never use task
        // IDs, session identifiers or labels supplied in protocol payloads.
        let enrollment = match &runtime.context.actor {
            crate::context::Actor::Named(id) => Some(id.clone()),
            _ if origin == Origin::A2A => crate::caller::current_caller(),
            _ => None,
        };
        let owner = enrollment
            .as_deref()
            .map(|id| tag(&config.salt, "owner", id));
        let event = Event {
            schema: 1,
            id: hex::encode(rand::random::<[u8; 16]>()),
            trace,
            utc: 0,
            sample_percent: config.sample,
            runtime_version: env!("CARGO_PKG_VERSION").into(),
            bundle: None,
            mode: None,
            model: None,
            origin,
            kind,
            action: None,
            gate: None,
            outcome: Outcome::Unknown,
            reason: None,
            expected: None,
            delivered: None,
            verified: None,
            duration_ms: 0,
            process_cpu_us: None,
            recovery: None,
            intervention: None,
            correction: None,
        };
        Some(Self {
            owner,
            db,
            config,
            event,
            start: Instant::now(),
            cpu: cpu_us(),
        })
    }

    fn identify(&mut self, runtime: &Runtime, bundle: &Bundle) {
        let mode = crate::provider::active_mode(&runtime.home, bundle);
        let model = if mode == "remote" {
            crate::provider::model_name(&runtime.home, bundle)
        } else {
            bundle.model_hash.clone()
        };
        self.event.model =
            (!model.is_empty() && mode != "core").then(|| tag(&self.config.salt, "model", &model));
        self.event.mode = Some(mode);
        self.event.bundle = Some(tag(&self.config.salt, "bundle", &bundle.bundle_hash));
    }

    fn identify_current(&mut self, runtime: &Runtime) {
        if let Ok(bundle) = runtime.current_bundle() {
            self.identify(runtime, &bundle);
        }
    }

    pub fn boot(runtime: &Runtime) -> Option<Self> {
        if !runtime.home.root.join(store::FILE).exists() {
            return None;
        }
        Self::begin(
            runtime,
            Kind::Boot,
            Origin::System,
            &hex::encode(rand::random::<[u8; 16]>()),
        )
    }

    pub fn task(runtime: &Runtime, task_id: &str) -> Option<Self> {
        let mut obs = Self::begin(runtime, Kind::Task, Origin::A2A, task_id)?;
        obs.identify_current(runtime);
        Some(obs)
    }

    pub fn turn(runtime: &Runtime) -> Option<Self> {
        let context = &runtime.context;
        // A2A emits its terminal event only after checking the deliverable.
        if context.origin == Origin::A2A && context.task_id.is_some() {
            return None;
        }
        let mut obs = Self::begin(runtime, Kind::Turn, context.origin, &context.request_id)?;
        obs.identify_current(runtime);
        Some(obs)
    }

    pub fn action(
        runtime: &Runtime,
        bundle: &Bundle,
        action: &str,
        request_id: &str,
    ) -> Option<Self> {
        let context = &runtime.context;
        let key = match context.origin {
            Origin::Direct => request_id,
            Origin::A2A => context.task_id.as_deref().unwrap_or(&context.request_id),
            _ => &context.request_id,
        };
        let mut obs = Self::begin(runtime, Kind::Action, context.origin, key)?;
        obs.identify(runtime, bundle);
        obs.event.action = Some(
            if known_action(action) {
                action
            } else {
                "other"
            }
            .into(),
        );
        Some(obs)
    }

    pub fn finish_action(
        mut self,
        result: &std::result::Result<String, GateError>,
        decision: Option<Decision>,
    ) {
        self.event.gate = decision;
        self.event.outcome = match result {
            Ok(_) => Outcome::Completed,
            Err(GateError::Denied(reason)) if reason.starts_with("effect unknown after") => {
                self.event.reason = Some(Reason::EffectUnknown);
                Outcome::Unknown
            }
            Err(GateError::Denied(_)) if decision == Some(Decision::ApprovalRequired) => {
                Outcome::ApprovalRequired
            }
            Err(GateError::Denied(reason)) => {
                self.event.reason = Some(
                    if decision == Some(Decision::Admitted)
                        && self.event.action.as_deref() == Some("file.read")
                    {
                        Reason::ReadRejected
                    } else {
                        Reason::from_error(reason)
                    },
                );
                Outcome::Denied
            }
            Err(_) => Outcome::Failed,
        };
        self.save();
    }

    pub fn finish_task(mut self, job: &Value, completed: Option<bool>) {
        self.event.outcome = match completed {
            Some(true) => Outcome::Completed,
            Some(false) => Outcome::Failed,
            None => Outcome::Unknown,
        };
        let expected = job["expected"].is_string();
        self.event.expected = Some(expected);
        if expected {
            self.event.delivered = job["delivered"].as_bool();
            self.event.verified = job["verified"].as_bool();
            if self.event.verified == Some(false) {
                self.event.reason = Some(Reason::from_job(job));
            }
        }
        self.save();
    }

    pub fn finish_boot(
        mut self,
        runtime: &Runtime,
        result: &std::result::Result<String, RuntimeError>,
    ) {
        if let Ok(message) = result {
            self.event.recovery = Some(if message.starts_with("recovered ") {
                Recovery::Succeeded
            } else {
                Recovery::None
            });
            self.identify_current(runtime);
        }
        self.finish_turn(result);
    }

    pub fn finish_turn(mut self, result: &std::result::Result<String, RuntimeError>) {
        self.event.outcome = match result {
            Ok(_) => Outcome::Completed,
            Err(error) => {
                self.event.reason = Some(Reason::from_error(&error.to_string()));
                Outcome::Failed
            }
        };
        self.save();
    }

    fn save(mut self) {
        self.event.utc = store::now();
        self.event.duration_ms = self.start.elapsed().as_millis() as u64;
        self.event.process_cpu_us = self.cpu.and_then(|start| cpu_us()?.checked_sub(start));
        if self
            .event
            .validate()
            .and_then(|_| {
                store::record(
                    &mut self.db,
                    self.config.epoch,
                    &self.event,
                    self.owner.as_deref(),
                )
            })
            .is_err()
        {
            warn();
        }
    }
}
