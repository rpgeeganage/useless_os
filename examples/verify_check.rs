//! Verify a private verification receipt without contacting the device or executing packet content.
use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{io::Read, process::ExitCode};

const KIND: &str = "useless.os/verification/v1";
const LIMIT: u64 = 64 * 1024;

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
enum Outcome {
    Pass,
    Fail,
    Inconclusive,
    Invalid,
}

impl Outcome {
    fn code(self) -> u8 {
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

fn verify(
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

fn run() -> (Outcome, Option<Value>, Option<&'static str>) {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let [job, version, base, head, pinned] = &args[..] else {
        return (
            Outcome::Invalid,
            None,
            Some("usage: verify_check JOB VERSION BASE HEAD TRUSTED_PUBLIC_KEY_HEX < receipt.json"),
        );
    };
    let mut raw = Vec::new();
    if std::io::stdin()
        .take(LIMIT + 1)
        .read_to_end(&mut raw)
        .is_err()
        || raw.len() as u64 > LIMIT
    {
        return (Outcome::Invalid, None, Some("invalid receipt"));
    }
    let packet = match serde_json::from_slice(&raw) {
        Ok(packet) => packet,
        Err(_) => return (Outcome::Invalid, None, Some("invalid receipt")),
    };
    match verify(&packet, job, version, base, head, pinned) {
        Ok((outcome, view)) => (outcome, Some(view), None),
        Err(outcome) => (outcome, None, Some("invalid receipt")),
    }
}

fn main() -> ExitCode {
    let (outcome, view, error) = run();
    if let Some(view) = view {
        println!("{view}");
    } else if let Some(error) = error {
        eprintln!("{error}");
    }
    ExitCode::from(outcome.code())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn sample_payload(verdict: &str, cleanup: &str) -> String {
        json!({
            "kind": KIND,
            "job": "check-17",
            "attempt": "aa".repeat(32),
            "repo_id": 17,
            "change": 4,
            "base_revision": "a".repeat(40),
            "base_archive": "b".repeat(64),
            "head_revision": "c".repeat(40),
            "head_archive": "d".repeat(64),
            "suite": "sales-fix",
            "version": "v3",
            "policy": "f".repeat(64),
            "dependency": "e".repeat(64),
            "runtime": "rootless-1",
            "requested_engine": "container",
            "observed_engine": "container",
            "attempt_number": 1,
            "verdict": verdict,
            "cleanup": cleanup,
            "completed": 2
        })
        .to_string()
    }

    fn packet(signer: &SigningKey, payload: &str) -> Value {
        json!({
            "payload": payload,
            "signature": hex::encode(signer.sign(payload.as_bytes()).to_bytes()),
            "public_key": hex::encode(signer.verifying_key().as_bytes())
        })
    }

    fn check(packet: &Value, pinned: &str) -> Outcome {
        match verify(
            packet,
            "check-17",
            "v3",
            &"a".repeat(40),
            &"c".repeat(40),
            pinned,
        ) {
            Ok((outcome, view)) => {
                assert_eq!(view["signature_verified"], true);
                assert!(view.get("input").is_none());
                outcome
            }
            Err(outcome) => outcome,
        }
    }

    #[test]
    fn uos_v12_valid_pass_exits_zero() {
        let signer = SigningKey::from_bytes(&[7; 32]);
        let key = hex::encode(signer.verifying_key().as_bytes());
        let payload = sample_payload("pass", "clear");
        let packet = packet(&signer, &payload);
        assert_eq!(check(&packet, &key), Outcome::Pass);
        assert_eq!(Outcome::Pass.code(), 0);
        assert!(!payload.contains("2 3"));
        assert!(!payload.contains("expect"));
    }

    #[test]
    fn uos_v12_failed_check_differs_from_malformed_and_rejects_tampering() {
        let signer = SigningKey::from_bytes(&[7; 32]);
        let key = hex::encode(signer.verifying_key().as_bytes());
        let fail = packet(&signer, &sample_payload("fail", "clear"));
        assert_eq!(check(&fail, &key), Outcome::Fail);
        assert_ne!(Outcome::Fail.code(), Outcome::Invalid.code());
        assert_ne!(Outcome::Fail.code(), 0);
        let stale = packet(
            &signer,
            &sample_payload("pass", "clear").replace(&"a".repeat(40), &"9".repeat(40)),
        );
        assert_eq!(check(&stale, &key), Outcome::Invalid);
        let wrong_head = packet(
            &signer,
            &sample_payload("pass", "clear").replace(&"c".repeat(40), &"8".repeat(40)),
        );
        assert_eq!(check(&wrong_head, &key), Outcome::Invalid);
        assert_eq!(
            check(
                &packet(&signer, &sample_payload("pass", "clear")),
                &hex::encode([1; 32])
            ),
            Outcome::Invalid
        );
        let mut extra = packet(&signer, &sample_payload("pass", "clear"));
        extra["override"] = json!(true);
        assert_eq!(check(&extra, &key), Outcome::Invalid);
        let mut bad_sig = packet(&signer, &sample_payload("pass", "clear"));
        bad_sig["signature"] = json!("00".repeat(64));
        assert_eq!(check(&bad_sig, &key), Outcome::Invalid);
        let change = packet(
            &signer,
            r#"{"kind":"useless.os/verified-change","passed":true}"#,
        );
        assert_eq!(check(&change, &key), Outcome::Invalid);
        let mut unpinned = packet(&signer, &sample_payload("pass", "clear"));
        unpinned["public_key"] = json!(hex::encode([1; 32]));
        assert_eq!(check(&unpinned, &key), Outcome::Invalid);
    }
}
