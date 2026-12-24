use super::capture::{Kind, Outcome, Reason, Recovery};
use super::{replay, store, Event, Result};
use rusqlite::Connection;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::Write;

#[derive(Serialize, Default)]
struct Labels {
    yes: u64,
    no: u64,
    unmeasured: u64,
}

impl Labels {
    fn add(&mut self, label: Option<bool>) {
        match label {
            Some(true) => self.yes += 1,
            Some(false) => self.no += 1,
            None => self.unmeasured += 1,
        }
    }
}

#[derive(Serialize, Default)]
struct Counts {
    events: u64,
    outcomes: BTreeMap<Outcome, u64>,
    verified: u64,
    verification_failed: u64,
    unmeasured: u64,
    completed_without_passing_check: u64,
}

impl Counts {
    fn add(&mut self, e: &Event) {
        self.events += 1;
        *self.outcomes.entry(e.outcome).or_default() += 1;
        match e.verified {
            Some(true) => self.verified += 1,
            Some(false) => {
                self.verification_failed += 1;
                if e.outcome == Outcome::Completed {
                    self.completed_without_passing_check += 1;
                }
            }
            None => self.unmeasured += 1,
        }
    }
}

#[derive(Default)]
pub(super) struct Summary {
    by_kind: BTreeMap<Kind, Counts>,
    gate: BTreeMap<crate::gate::Decision, u64>,
    by_action: BTreeMap<String, Counts>,
    by_origin: BTreeMap<String, Counts>,
    by_model: BTreeMap<String, BTreeMap<Kind, Counts>>,
    by_bundle: BTreeMap<String, BTreeMap<Kind, Counts>>,
    reasons: BTreeMap<Reason, u64>,
    recovery: BTreeMap<Recovery, u64>,
    corrections: Labels,
    interventions: Labels,
    durations: BTreeMap<Kind, Vec<u64>>,
    events: u64,
    needs_review: u64,
}

impl Summary {
    pub(super) fn add(&mut self, e: &Event) {
        self.events += 1;
        self.needs_review += u64::from(e.needs_review());
        self.by_kind.entry(e.kind).or_default().add(e);
        if let Some(decision) = e.gate {
            *self.gate.entry(decision).or_default() += 1;
        }
        self.by_origin
            .entry(format!("{:?}", e.origin))
            .or_default()
            .add(e);
        if let Some(action) = &e.action {
            self.by_action.entry(action.clone()).or_default().add(e);
        }
        let model = e
            .model
            .as_ref()
            .or(e.mode.as_ref())
            .map_or("unknown", String::as_str);
        self.by_model
            .entry(model.to_owned())
            .or_default()
            .entry(e.kind)
            .or_default()
            .add(e);
        if let Some(bundle) = &e.bundle {
            self.by_bundle
                .entry(bundle.clone())
                .or_default()
                .entry(e.kind)
                .or_default()
                .add(e);
        }
        if let Some(reason) = e.reason {
            *self.reasons.entry(reason).or_default() += 1;
        }
        if let Some(recovery) = e.recovery {
            *self.recovery.entry(recovery).or_default() += 1;
        }
        self.corrections.add(e.correction);
        self.interventions.add(e.intervention);
        self.durations
            .entry(e.kind)
            .or_default()
            .push(e.duration_ms);
    }

    pub(super) fn finish(self, since: i64) -> Value {
        let mut latency = BTreeMap::new();
        for (kind, mut times) in self.durations {
            times.sort_unstable();
            let rank = |p: usize| times[(p * times.len()).div_ceil(100) - 1];
            latency.insert(kind, json!({"p50":rank(50),"p95":rank(95)}));
        }
        json!({"events":self.events, "since_utc":since,"needs_review":self.needs_review,
            "by_kind":self.by_kind,"by_action":self.by_action,"by_origin":self.by_origin,
            "by_model":self.by_model, "by_bundle":self.by_bundle,"reasons":self.reasons,"gate":self.gate,
            "interventions":self.interventions, "corrections":self.corrections,
            "recovery":self.recovery, "latency_ms":latency})
    }
}

pub(super) fn report(db: &Connection, since: i64) -> Result<Value> {
    let mut summary = Summary::default();
    store::visit(db, since, |e| {
        summary.add(&e);
        Ok(())
    })?;
    Ok(summary.finish(since))
}

pub(super) fn failure(e: &Event) -> Value {
    json!({"id":e.id,"trace":e.trace,"utc":e.utc,"kind":e.kind,
        "action":e.action,"gate":e.gate,"outcome":e.outcome,"reason":e.reason,
        "verified":e.verified,"correction":e.correction,"recovery":e.recovery,
        "replayable":replay::draft(e).is_some()})
}

pub(super) fn failures(db: &Connection, since: i64) -> Result<Value> {
    let mut values = Vec::new();
    store::visit(db, since, |e| {
        if e.needs_review() {
            values.push(failure(&e));
        }
        Ok(())
    })?;
    Ok(Value::Array(values))
}

pub(super) fn export(db: &Connection, since: i64, mut writer: impl Write) -> Result<()> {
    store::visit(db, since, |e| {
        serde_json::to_writer(&mut writer, &e)?;
        writeln!(writer)?;
        Ok(())
    })?;
    writer.flush()?;
    Ok(())
}
