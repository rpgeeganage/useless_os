//! Shared verifier for private check receipts.
use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;
use serde_json::{json, Value};

pub const KIND: &str = "useless.os/verification/v1";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    payload: String,
    signature: String,
    public_key: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    kind: String,
    job: String,
    attempt: String,
    repo_id: u64,
    change: u64,
    base_revision: String,
    base_archive: String,
    head_revision: String,
    head_archive: String,
    suite: String,
    version: String,
    policy: String,
    dependency: String,
    runtime: String,
    requested_engine: String,
    observed_engine: String,
    attempt_number: u8,
    verdict: String,
    cleanup: String,
    completed: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Pass,
    Fail,
    Inconclusive,
    Invalid,
}

impl Outcome {
    #[allow(dead_code)]
    pub fn code(self) -> u8 {
        match self {
            Self::Pass => 0,
            Self::Invalid => 2,
            Self::Fail => 3,
            Self::Inconclusive => 4,
        }
    }
}

fn hex32(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn hex40(value: &str) -> bool {
    value.len() == 40
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

pub fn verify(
    packet: &Value,
    job: &str,
    version: &str,
    base: &str,
    head: &str,
    pinned: &str,
) -> Result<(Outcome, Value), Outcome> {
    let envelope: Envelope =
        serde_json::from_value(packet.clone()).map_err(|_| Outcome::Invalid)?;
    let mut key = [0u8; 32];
    hex::decode_to_slice(pinned, &mut key).map_err(|_| Outcome::Invalid)?;
    let key = VerifyingKey::from_bytes(&key).map_err(|_| Outcome::Invalid)?;
    if envelope.public_key != hex::encode(key.as_bytes()) {
        return Err(Outcome::Invalid);
    }
    let bytes = hex::decode(&envelope.signature).map_err(|_| Outcome::Invalid)?;
    let signature = Signature::from_slice(&bytes).map_err(|_| Outcome::Invalid)?;
    key.verify_strict(envelope.payload.as_bytes(), &signature)
        .map_err(|_| Outcome::Invalid)?;
    let receipt: Receipt = serde_json::from_str(&envelope.payload).map_err(|_| Outcome::Invalid)?;
    if receipt.kind != KIND
        || receipt.job != job
        || receipt.version != version
        || receipt.base_revision != base
        || receipt.head_revision != head
        || receipt.repo_id == 0
        || receipt.change == 0
        || receipt.attempt_number == 0
        || receipt.completed == 0
        || !hex32(&receipt.attempt)
        || !hex40(&receipt.base_revision)
        || !hex40(&receipt.head_revision)
        || !hex32(&receipt.base_archive)
        || !hex32(&receipt.head_archive)
        || !hex32(&receipt.policy)
        || !hex32(&receipt.dependency)
        || receipt.suite.is_empty()
        || receipt.runtime.is_empty()
        || receipt.requested_engine.is_empty()
        || receipt.observed_engine.is_empty()
        || receipt.verdict == "pass" && receipt.requested_engine != receipt.observed_engine
        || !matches!(receipt.verdict.as_str(), "pass" | "fail" | "inconclusive")
    {
        return Err(Outcome::Invalid);
    }
    let outcome = match (receipt.verdict.as_str(), receipt.cleanup.as_str()) {
        ("pass", "clear") => Outcome::Pass,
        ("fail", _) => Outcome::Fail,
        _ => Outcome::Inconclusive,
    };
    Ok((
        outcome,
        json!({
            "job": receipt.job,
            "version": receipt.version,
            "base": receipt.base_revision,
            "head": receipt.head_revision,
            "verdict": receipt.verdict,
            "cleanup": receipt.cleanup,
            "signature_verified": true
        }),
    ))
}
