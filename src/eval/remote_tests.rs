use super::{
    access,
    remote::{handle, Reply},
    replay, store, Observation, Scope,
};
use crate::{auth, caller, Runtime};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::fs;

struct Device {
    _root: tempfile::TempDir,
    runtime: Runtime,
    db: Connection,
}

impl Device {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let runtime = Runtime::new(root.path(), root.path().join("inputs"));
        let home = &runtime.home;
        home.ensure_layout().unwrap();
        home.mark_booted().unwrap();
        fs::write(home.secrets_dir().join("auth.hash"), "test-marker").unwrap();
        for name in ["ann", "bob", "evaluator"] {
            auth::issue_caller(home, name).unwrap();
        }
        let db = store::open(home, true).unwrap().unwrap();
        db.execute("UPDATE settings SET enabled=1", []).unwrap();
        Self {
            _root: root,
            runtime,
            db,
        }
    }
    fn grant(&self, name: &str, scope: Scope, export: bool, cases: bool) -> String {
        access::grant(&self.runtime.home, &self.db, name, scope, export, cases).unwrap()["token"]
            .as_str()
            .unwrap()
            .into()
    }
    fn task(&self, name: Option<&str>, verified: bool) -> String {
        let id = name.map(|name| auth::eval_accounts(&self.runtime.home).unwrap()[name].clone());
        caller::with_caller(id, || {
            let obs = Observation::task(&self.runtime, &caller::new_id("task")).unwrap();
            obs.finish_task(&json!({"expected":"private.txt","readback":"classified","reason":"fact check failed",
                "delivered":true,"verified":verified}),Some(true));
        });
        self.db
            .query_row(
                "SELECT id FROM feed WHERE kind='event' ORDER BY seq DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap()
    }
    fn get(&self, token: &str, path: &str) -> Value {
        let path = format!("/eval/v1/{path}");
        match handle(&self.runtime.home, "GET", &path, token, "").unwrap() {
            Reply::Json(value) => value,
            Reply::Lines { data, cursor, more } => {
                json!({"jsonl":data,"next_cursor":cursor,"has_more":more})
            }
        }
    }
    fn denied(&self, token: &str, path: &str, status: u16) {
        let result = handle(&self.runtime.home, "GET", path, token, "");
        assert_eq!(result.err().map(|e| e.0), Some(status), "{path}");
    }
}

#[test]
fn ownership_applies_to_every_surface_and_survives_expiry_for_cases() {
    let d = Device::new();
    let ann = d.grant("ann", Scope::Own, true, true);
    let bob = d.grant("bob", Scope::Own, true, true);
    let all = d.grant("evaluator", Scope::All, true, true);
    let id = d.task(Some("ann"), false);
    let other = d.task(Some("bob"), false);
    d.task(None, true);
    for record in [&id, &other] {
        replay::review(&store::get(&d.db, record).unwrap(), true, &d.db).unwrap();
    }
    assert_eq!(d.get(&all, "status")["events"], 3);
    assert_eq!(d.get(&all, "status")["approved_cases"], 2);
    assert_eq!(d.get(&all, "report?since=7d")["events"], 3);
    assert_eq!(
        d.get(&all, "failures")["items"].as_array().unwrap().len(),
        2
    );
    assert_eq!(d.get(&ann, "status")["events"], 1);
    assert_eq!(d.get(&ann, "report")["needs_review"], 1);
    assert_eq!(d.get(&ann, "events")["items"][0]["id"], id);
    assert_eq!(d.get(&bob, "events")["items"][0]["id"], other);
    assert_eq!(d.get(&ann, "cases")["items"][0]["case_id"], id);
    for path in ["failures", "events", "export", "cases"] {
        let response = d.get(&ann, path).to_string();
        assert!(response.contains(&id));
        for private in [
            &other,
            "private.txt",
            "classified",
            "owner_tag",
            "acct-",
            &ann,
        ] {
            assert!(!response.contains(private));
        }
    }
    d.db.execute("UPDATE events SET utc=0", []).unwrap();
    assert_eq!(d.get(&all, "status")["events"], 0);
    assert_eq!(d.get(&all, "report")["events"], 0);
    assert_eq!(d.get(&all, "events")["items"], json!([]));
    assert_eq!(d.get(&all, "export")["jsonl"], "");
    assert_eq!(
        d.db.query_row("SELECT count(*) FROM events", [], |r| r.get::<_, u32>(0))
            .unwrap(),
        3
    );
    store::prune(&d.db, 1).unwrap();
    assert_eq!(d.get(&ann, "cases")["items"][0]["case_id"], id);
    assert_eq!(d.get(&bob, "cases")["items"].as_array().unwrap().len(), 1);
}

#[test]
fn grants_explicitly_separate_protocol_and_evaluation_credentials() {
    let d = Device::new();
    let home = &d.runtime.home;
    let normal = auth::issue_caller(home, "ann").unwrap();
    let normal = normal.split_whitespace().last().unwrap();
    let token = d.grant("ann", Scope::Own, false, false);
    assert!(!auth::token_accepted(home, &token));
    for invalid in ["", normal, "uev_invalid"] {
        d.denied(invalid, "/eval/v1/status", 401);
    }
    for path in [
        "/eval/v1/export",
        "/eval/v1/events",
        "/eval/v1/cases",
        "/api/status",
        "/a2a",
        "/acp",
    ] {
        d.denied(&token, path, 403);
    }
    let grants = access::list(home, &d.db).unwrap();
    assert_eq!(grants[0]["permissions"], json!(["eval.read.self"]));
    assert!(!grants.to_string().contains(&token));
    assert_eq!(
        handle(home, "POST", "/eval/v1/approve", &token, "")
            .err()
            .unwrap()
            .0,
        405
    );
    auth::issue_caller(home, "ann").unwrap();
    assert_eq!(d.get(&token, "status")["enabled"], true);
    let next = d.grant("ann", Scope::All, true, true);
    d.denied(&token, "/eval/v1/report", 401);
    access::revoke(home, &d.db, "ann").unwrap();
    d.denied(&next, "/eval/v1/status", 401);
    let old = d.grant("ann", Scope::All, true, true);
    auth::revoke_caller(home, "ann").unwrap();
    auth::issue_caller(home, "ann").unwrap();
    d.denied(&old, "/eval/v1/status", 401);
    assert_eq!(access::list(home, &d.db).unwrap(), json!([]));
}

#[test]
fn cursor_pages_are_resumable_scoped_and_include_late_label_updates() {
    let d = Device::new();
    let ann = d.grant("ann", Scope::Own, true, false);
    let all = d.grant("evaluator", Scope::All, true, false);
    let first = d.task(Some("ann"), true);
    d.task(Some("bob"), true);
    let second = d.task(Some("ann"), false);
    let page = d.get(&ann, "events?limit=1");
    assert_eq!(page["has_more"], true);
    assert_eq!(page["items"][0]["id"], first);
    let cursor = page["next_cursor"].as_str().unwrap();
    let next = d.get(&ann, &format!("events?limit=1&cursor={cursor}"));
    assert_eq!(next["items"][0]["id"], second);
    assert_eq!(next["has_more"], false);
    let c = next["next_cursor"].as_str().unwrap();
    let resume = format!("events?cursor={c}");
    assert_eq!(d.get(&ann, &resume)["items"], json!([]));
    d.db.execute(
        "UPDATE events SET data=json_set(data,'$.correction',json('true')) WHERE id=?1",
        [&first],
    )
    .unwrap();
    let changed = d.get(&ann, &resume);
    assert_eq!(changed["items"][0]["id"], first);
    assert_eq!(changed["items"][0]["correction"], true);
    let rows = d.get(&ann, "export?limit=1");
    assert_eq!(rows["has_more"], true);
    let jsonl = rows["jsonl"].as_str().unwrap();
    assert!(jsonl.ends_with('\n'));
    assert_eq!(serde_json::from_str::<Value>(jsonl).unwrap()["id"], second);
    d.denied(&all, &format!("/eval/v1/events?cursor={cursor}"), 400);
    d.denied(&ann, &format!("/eval/v1/export?cursor={cursor}"), 400);
    d.denied(
        &ann,
        &format!("/eval/v1/events?since=7d&cursor={cursor}"),
        400,
    );
    for query in [
        "?limit=0",
        "?limit=201",
        "?cursor=abc",
        "?scope=all",
        "?caller=bob",
        "?since=0d",
        "?limit=1&limit=2",
    ] {
        d.denied(&ann, &format!("/eval/v1/events{query}"), 400);
    }
}

#[test]
fn a2c_discovery_and_dispatch_are_confined_to_evaluation() {
    let d = Device::new();
    let token = d.grant("ann", Scope::Own, true, false);
    let home = &d.runtime.home;
    let id = d.task(Some("ann"), true);
    let run = |msg: Value| match handle(home, "POST", "/a2c", &token, &msg.to_string()).unwrap() {
        Reply::Json(v) => v,
        _ => panic!(),
    };
    let Reply::Json(catalog) = handle(home, "GET", "/a2c/tools", &token, "").unwrap() else {
        panic!()
    };
    let handshake = run(json!({"type":"HANDSHAKE","session_id":"s"}));
    assert_eq!(catalog["tools"], handshake["tools"]);
    assert_eq!(catalog["tools"].as_array().unwrap().len(), 5);
    for tool in [
        "file.read",
        "eval.cases",
        "eval.mark",
        "eval.enable",
        "eval.approve",
        "eval.replay",
    ] {
        assert_eq!(
            run(json!({"type":"ACTION","tool":tool}))["error"]["code"],
            "PERMISSION_DENIED"
        );
    }
    let action = json!({"type":"ACTION","session_id":"s","tool_call_id":"t","tool":"eval.events","args":{"limit":2}});
    let value = run(action.clone());
    let output: Value = serde_json::from_str(value["output"].as_str().unwrap()).unwrap();
    assert_eq!(output["items"][0]["id"], id);
    d.task(Some("ann"), false);
    let again = run(action);
    assert_eq!(
        serde_json::from_str::<Value>(again["output"].as_str().unwrap()).unwrap()["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(d.get(&token, "status")["events"], 2);
    assert_eq!(
        run(json!({"type":"ACTION","tool":"eval.events","args":{"owner":"bob"}}))["status"],
        "error"
    );
}

#[test]
fn pre_upgrade_rows_are_never_assigned_to_a_reader() {
    let d = Device::new();
    let id = d.task(Some("ann"), false);
    replay::review(&store::get(&d.db, &id).unwrap(), true, &d.db).unwrap();
    d.db.execute_batch(
        "DROP TRIGGER added; DROP TRIGGER labeled; DROP TRIGGER expired;
        DROP TRIGGER approved; DROP TABLE feed; DROP TABLE readers; PRAGMA user_version=0;",
    )
    .unwrap();
    let migrated = store::open(&d.runtime.home, false).unwrap().unwrap();
    drop(migrated);
    let ann = d.grant("ann", Scope::Own, true, true);
    let all = d.grant("evaluator", Scope::All, true, true);
    assert_eq!(d.get(&ann, "status")["events"], 0);
    assert_eq!(d.get(&ann, "status")["approved_cases"], 0);
    assert_eq!(d.get(&all, "status")["events"], 1);
    assert_eq!(d.get(&all, "cases")["items"][0]["case_id"], id);
}
