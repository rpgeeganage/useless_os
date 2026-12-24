use rusqlite::Connection;
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use tempfile::TempDir;
use useless_os::{a2a, Runtime};

struct Device {
    _root: TempDir,
    runtime: Runtime,
}

impl Device {
    fn boot() -> Self {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("inputs");
        fs::create_dir_all(source.join("models")).unwrap();
        for file in [
            "llm.json",
            "prompt.md",
            "policy.json",
            "models/stub.weights",
        ] {
            fs::copy(Path::new("trusted").join(file), source.join(file)).unwrap();
        }
        let runtime = Runtime::new(root.path().join("home"), source);
        runtime.init().unwrap();
        runtime.boot().unwrap();
        Self {
            _root: root,
            runtime,
        }
    }

    fn cli(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_useless"))
            .arg("--home")
            .arg(&self.runtime.home.root)
            .arg("eval")
            .args(args)
            .output()
            .unwrap()
    }

    fn success(&self, args: &[&str]) -> String {
        let output = self.cli(args);
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    }

    fn json(&self, args: &[&str]) -> Value {
        serde_json::from_str(&self.success(args)).unwrap()
    }

    fn events(&self) -> Vec<Value> {
        self.success(&["export", "--format", "jsonl"])
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn db(&self) -> std::path::PathBuf {
        self.runtime.home.root.join("evaluation.sqlite3")
    }
}

#[test]
fn opt_in_private_export_and_operator_feedback() {
    let d = Device::boot();
    assert_eq!(d.json(&["status"])["enabled"], false);
    assert!(!d.db().exists());
    let secret = "sensitive-payload-123";
    let path = "private-customer-report.txt";
    d.runtime
        .execute("file.write", Some(path), Some(secret))
        .unwrap();
    assert!(!d.db().exists());
    assert_eq!(
        d.json(&["enable", "--retention-days", "2"])["enabled"],
        true
    );
    assert!(d.success(&["export"]).is_empty());
    assert_eq!(
        d.runtime.execute("file.read", Some(path), None).unwrap(),
        secret
    );
    assert!(d
        .runtime
        .execute("private-unknown-tool", Some(path), Some(secret))
        .is_err());
    let rows = d.events();
    assert_eq!(rows.len(), 2);
    let ok = rows.iter().find(|r| r["action"] == "file.read").unwrap();
    assert_eq!(ok["outcome"], "completed");
    assert_eq!(ok["gate"], "admitted");
    assert!(ok["verified"].is_null());
    assert_ne!(
        ok["trace"],
        rows.iter().find(|r| r["action"] == "other").unwrap()["trace"]
    );
    assert_eq!(ok["schema"], 1);
    assert_eq!(ok["mode"], "stub");
    assert!(ok["duration_ms"].is_number());
    assert_eq!(ok["model"].as_str().unwrap().len(), 32);
    let id = ok["id"].as_str().unwrap();
    assert!(!d.cli(&["approve", id]).status.success());
    assert!(!d.cli(&["mark", id]).status.success());
    let mark = d.json(&["mark", id, "--correction", "yes", "--intervention", "no"]);
    assert_eq!(mark["correction"], true);
    assert_eq!(mark["intervention"], false);
    let changed = d.json(&["mark", id, "--recovery", "succeeded"]);
    assert_eq!(changed["correction"], true);
    let report = d.json(&["report", "--since", "7d"]);
    assert_eq!(report["by_kind"]["action"]["events"], 2);
    assert_eq!(report["gate"]["admitted"], 1);
    assert_eq!(report["gate"]["not_in_policy"], 1);
    assert_eq!(report["by_kind"]["action"]["unmeasured"], 2);
    assert_eq!(report["corrections"]["yes"], 1);
    assert_eq!(report["interventions"]["no"], 1);
    assert_eq!(report["recovery"]["succeeded"], 1);
    assert_eq!(d.json(&["failures"]).as_array().unwrap().len(), 2);
    let file = d.runtime.home.root.join("review.jsonl");
    let args = [
        "export",
        "--format",
        "jsonl",
        "--output",
        file.to_str().unwrap(),
    ];
    assert!(d.success(&args).is_empty());
    let content = fs::read_to_string(&file).unwrap();
    assert!(!d.cli(&args).status.success());
    assert_eq!(fs::read_to_string(&file).unwrap(), content);
    assert_eq!(content, d.success(&["export"]));
    for sensitive in [secret, path, "private-unknown-tool", "useless-stub"] {
        assert!(!content.contains(sensitive));
        assert!(!String::from_utf8_lossy(&fs::read(d.db()).unwrap()).contains(sensitive));
    }
    #[cfg(unix)]
    for path in [file, d.db()] {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o077, 0);
    }
    assert_eq!(d.json(&["disable"])["enabled"], false);
    d.runtime.execute("file.read", Some(path), None).unwrap();
    assert_eq!(d.events().len(), 2);
    assert_eq!(d.json(&["enable"])["retention_days"], 2);
}

#[test]
fn supported_failures_require_approval_and_survive_expiry() {
    let d = Device::boot();
    d.success(&["enable", "--retention-days", "1"]);
    assert!(d
        .runtime
        .execute("file.read", Some("private.txt"), None)
        .is_err());
    let failures = d.json(&["failures"]);
    let id = failures[0]["id"].as_str().unwrap();
    assert_eq!(failures[0]["replayable"], true);
    assert_eq!(failures[0]["gate"], "admitted");
    assert_eq!(d.json(&["review", id])["approved"], false);
    assert!(!d.cli(&["replay", id]).status.success());
    assert_eq!(d.json(&["approve", id])["approved"], true);
    assert_eq!(d.json(&["approve", id])["approved"], true);
    assert_eq!(d.json(&["cases"]).as_array().unwrap().len(), 1);
    let db = Connection::open(d.db()).unwrap();
    db.execute("UPDATE events SET utc=unixepoch()-7200", [])
        .unwrap();
    assert_eq!(d.json(&["report", "--since", "1h"])["events"], 0);
    assert!(d.success(&["export", "--since", "1h"]).is_empty());
    assert_eq!(d.json(&["failures", "--since", "1h"]), json!([]));
    db.execute("UPDATE events SET utc=unixepoch()-172800", [])
        .unwrap();
    assert_eq!(d.json(&["enable", "--retention-days", "10"])["events"], 0);
    assert!(!d.cli(&["review", id]).status.success());
    assert_eq!(d.json(&["replay", id])["passed"], true);
    assert!(!d.runtime.home.workspace_dir().join("sample.txt").exists());
    assert_eq!(d.json(&["status"])["events"], 0);
}

#[test]
fn failed_a2a_delivery_deduplicates_and_produces_an_isolated_case() {
    let d = Device::boot();
    d.success(&["enable"]);
    // Stop before contacting an owner. The accepted task still runs the job check.
    fs::remove_file(d.runtime.home.boot_path()).unwrap();
    let request = json!({"method":"SendMessage","id":1,"params":{"message":{
        "messageId":"private-message", "parts":[{"text":"Write private.txt with secret-data."}]}}});
    let response = a2a::handle(&d.runtime, &request.to_string());
    assert_eq!(
        response["result"]["task"]["status"]["state"], "TASK_STATE_FAILED",
        "{response}"
    );
    a2a::handle(&d.runtime, &request.to_string());
    let events = d.events();
    assert_eq!(events.len(), 1);
    let e = &events[0];
    assert_eq!(e["kind"], "task");
    assert_eq!(e["expected"], true);
    assert_eq!(e["delivered"], false);
    assert_eq!(e["verified"], false);
    assert_eq!(e["reason"], "missing_deliverable");
    assert!(!e.to_string().contains("private"));
    assert!(!e.to_string().contains("secret-data"));
    let id = e["id"].as_str().unwrap();
    assert_eq!(d.json(&["approve", id])["approved"], true);
    assert_eq!(d.json(&["replay", id])["passed"], true);
    for (answer, passes) in [
        ("unresolved cause: disk full while saving", true),
        ("no evidence", false),
    ] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_useless"))
            .arg("--home")
            .arg(&d.runtime.home.root)
            .args(["eval", "replay", id, "--candidate-stdin"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(answer.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert_eq!(out.status.success(), passes);
        let result: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(result["candidate_verified"], passes);
        assert!(!result.to_string().contains(answer));
    }
}

#[test]
fn shared_trace_guest_exclusion_and_automatic_boot_recovery() {
    use useless_os::context::{Actor, Origin, RequestContext};
    let d = Device::boot();
    d.success(&["enable"]);
    let a2a = d.runtime.for_request(
        RequestContext::new(Origin::A2A, Actor::Named("private-caller".into()))
            .with_ids(Some("private-task".into()), None),
    );
    for _ in 0..2 {
        let _ = a2a.execute("file.read", Some("missing.txt"), None);
    }
    assert!(a2a.turn("", &[]).is_err());
    let guest = d.runtime.for_request(RequestContext::new(
        Origin::Guest,
        Actor::Guest("private-guest".into()),
    ));
    let _ = guest.execute("time.read", None, None);
    let actions = d.events();
    assert_eq!(actions.len(), 2);
    assert_eq!(actions[0]["trace"], actions[1]["trace"]);
    assert_ne!(actions[0]["id"], actions[1]["id"]);
    assert!(!serde_json::to_string(&actions)
        .unwrap()
        .contains("private-"));
    assert!(d.runtime.turn("", &[]).is_err());
    fs::write(d.runtime.trusted_dir.join("prompt.md"), "unsigned change").unwrap();
    assert!(d.runtime.boot().unwrap().starts_with("recovered "));
    let events = d.events();
    let turn = events.iter().find(|e| e["kind"] == "turn").unwrap();
    assert_eq!(turn["origin"], "OwnerChat");
    assert_eq!(turn["outcome"], "failed");
    let boot = events.iter().find(|e| e["kind"] == "boot").unwrap();
    assert_eq!(boot["recovery"], "succeeded");
    assert!(!d
        .cli(&["mark", boot["id"].as_str().unwrap(), "--recovery", "failed"])
        .status
        .success());
}

#[test]
fn malformed_or_unsafe_store_cannot_block_work_or_leak_via_export() {
    let d = Device::boot();
    for args in [
        ["enable", "--sample-percent", "0"],
        ["enable", "--sample-percent", "101"],
        ["enable", "--retention-days", "366"],
        ["report", "--since", "0h"],
    ] {
        assert!(!d.cli(&args).status.success());
    }
    assert!(!d.db().exists());
    #[cfg(unix)]
    {
        let other = d.runtime.home.root.join("other");
        fs::write(&other, "untouched").unwrap();
        std::os::unix::fs::symlink(&other, d.db()).unwrap();
        assert!(!d.cli(&["enable"]).status.success());
        assert_eq!(fs::read_to_string(other).unwrap(), "untouched");
        fs::remove_file(d.db()).unwrap();
    }
    d.success(&["enable"]);
    d.runtime.execute("time.read", None, None).unwrap();
    let db = Connection::open(d.db()).unwrap();
    db.execute(
        "UPDATE events SET data=json_set(data,'$.action','private-content')",
        [],
    )
    .unwrap();
    let output = d.cli(&["export"]);
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(!String::from_utf8_lossy(&output.stderr).contains("private-content"));
    db.execute("DROP TABLE events", []).unwrap();
    assert!(d.runtime.execute("time.read", None, None).is_ok());
}
