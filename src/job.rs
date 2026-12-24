use crate::state::Home;
use serde_json::{json, Value};
use std::fs;
use std::io::Read;
use std::path::Path;
use std::time::SystemTime;

pub fn expected_path(prompt: &str) -> Option<String> {
    let lower = prompt.to_ascii_lowercase();
    for marker in ["write ", "create ", "save "] {
        if let Some(at) = lower.find(marker) {
            let rest = prompt[at + marker.len()..].trim_start();
            let rest = rest.strip_prefix('`').unwrap_or(rest);
            let name = rest
                .split(|ch: char| ch.is_whitespace() || ch == '`' || ch == ',' || ch == '.')
                .next()
                .unwrap_or("")
                .trim_matches(|ch: char| ch == '"' || ch == '\'');
            if looks_like_file(name) {
                return Some(name.to_string());
            }
            if rest.contains('.') {
                let file = rest
                    .split(|ch: char| ch.is_whitespace() || ch == '`' || ch == ',')
                    .next()
                    .unwrap_or("")
                    .trim_matches(|ch: char| ch == '"' || ch == '\'' || ch == '.');
                if looks_like_file(file) {
                    return Some(file.to_string());
                }
            }
        }
    }
    None
}

fn looks_like_file(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty()
        && name.len() <= 80
        && name.contains('.')
        && !name.contains('/')
        && !name.contains('\\')
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_'))
}

pub fn bind(home: &Home, task_id: &str, prompt: &str, started: SystemTime) -> Value {
    let expected = expected_path(prompt);
    let record = json!({
        "task_id": task_id,
        "expected": expected,
        "started_ms": started
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|item| item.as_millis() as u64)
            .unwrap_or(0),
        "delivered": false,
        "verified": false,
        "reason": if expected.is_some() { "pending" } else { "no declared deliverable" }
    });
    let _ = save(home, task_id, &record);
    record
}

pub fn check(home: &Home, task_id: &str, workspace: &Path, prompt: &str) -> Value {
    let mut record =
        load(home, task_id).unwrap_or_else(|| bind(home, task_id, prompt, SystemTime::now()));
    let Some(expected) = record
        .get("expected")
        .and_then(|value| value.as_str())
        .map(|value| value.to_string())
    else {
        record["delivered"] = json!(false);
        record["verified"] = json!(false);
        record["reason"] = json!("no declared deliverable");
        let _ = save(home, task_id, &record);
        return record;
    };
    let path = workspace.join(&expected);
    if !path.is_file() {
        record["delivered"] = json!(false);
        record["verified"] = json!(false);
        record["reason"] = json!("missing deliverable");
        let _ = save(home, task_id, &record);
        return record;
    }
    let started_ms = record
        .get("started_ms")
        .and_then(|value| value.as_u64())
        .unwrap_or(0);
    if let Ok(meta) = fs::metadata(&path) {
        if let Ok(modified) = meta.modified() {
            let modified_ms = modified
                .duration_since(SystemTime::UNIX_EPOCH)
                .map(|item| item.as_millis() as u64)
                .unwrap_or(0);
            if started_ms > 0 && modified_ms + 1000 < started_ms {
                record["delivered"] = json!(false);
                record["verified"] = json!(false);
                record["reason"] = json!("stale deliverable");
                let _ = save(home, task_id, &record);
                return record;
            }
        }
    }
    let text = fs::read_to_string(&path).unwrap_or_default();
    if text.trim().is_empty() {
        record["delivered"] = json!(true);
        record["verified"] = json!(false);
        record["reason"] = json!("empty deliverable");
        let _ = save(home, task_id, &record);
        return record;
    }
    let facts = fact_check(prompt, &text, workspace);
    let delivery = true;
    let fields = facts
        .get("fields")
        .and_then(|value| value.as_bool())
        .unwrap_or(true);
    let factual = facts
        .get("facts")
        .and_then(|value| value.as_bool())
        .unwrap_or(true);
    record["delivered"] = json!(delivery);
    record["readback"] = json!(text);
    record["facts"] = facts.clone();
    record["scores"] = json!({
        "delivery": delivery,
        "fields": fields,
        "facts": factual
    });
    let verified = delivery && fields && factual;
    record["verified"] = json!(verified);
    record["reason"] = json!(if verified {
        "verified"
    } else if !fields {
        "field check failed"
    } else {
        "fact check failed"
    });
    let _ = save(home, task_id, &record);
    record
}

fn fact_check(prompt: &str, text: &str, workspace: &Path) -> Value {
    let prompt_l = prompt.to_ascii_lowercase();
    if open_job_output(prompt).is_some() {
        return check_open_job(prompt, text, workspace);
    }
    let text_l = normalize_report(text).to_ascii_lowercase();
    let wants_unknown = prompt_l.contains("unknown") || prompt_l.contains("no recorded cause");
    let wants_cause = prompt_l.contains("unresolved cause") || prompt_l.contains("cause");
    let fields = if wants_unknown {
        text_l.contains("unknown")
    } else if wants_cause {
        claimed_cause(&text_l).is_some() || text_l.contains("unknown")
    } else {
        true
    };
    if wants_unknown {
        return json!({
            "ok": fields,
            "fields": fields,
            "facts": fields,
            "required": ["unknown"]
        });
    }
    let mut factual = true;
    let mut required: Vec<String> = Vec::new();
    if let Some(log_name) = log_name(prompt) {
        let log_path = workspace.join(&log_name);
        if let Ok(log) = fs::read_to_string(&log_path) {
            let remaining = remaining_faults(&log);
            required.push("claimed cause must match a remaining fault or unknown".into());
            if let Some(cause) = claimed_cause(&text_l) {
                if cause == "unknown" {
                    factual = remaining.is_empty();
                } else if remaining.is_empty() {
                    factual = false;
                } else {
                    factual = remaining.iter().any(|fault| cause_matches(&cause, fault));
                }
            } else if !remaining.is_empty() {
                factual = remaining
                    .iter()
                    .any(|fault| text_l.contains(&fault.to_ascii_lowercase()));
            }
            let recovered = recovered_issues(&log);
            if !recovered.is_empty() {
                required.push("recovered issue must name a restored fault".into());
                let claimed = claimed_recovered(&text_l);
                factual = factual
                    && match claimed.as_deref() {
                        Some("none") | Some("unknown") | None => false,
                        Some(issue) => recovered.iter().any(|item| cause_matches(issue, item)),
                    };
            }
        }
    }
    json!({
        "ok": fields && factual,
        "fields": fields,
        "facts": factual,
        "required": required
    })
}

pub(crate) fn open_job_output(prompt: &str) -> Option<String> {
    prompt
        .to_ascii_lowercase()
        .contains("with only the remaining open job")
        .then(|| expected_path(prompt))
        .flatten()
}

fn check_open_job(prompt: &str, text: &str, workspace: &Path) -> Value {
    let output = expected_path(prompt);
    let source = prompt
        .split_whitespace()
        .skip_while(|word| !word.eq_ignore_ascii_case("read"))
        .nth(1)
        .map(|name| name.trim_matches(['`', '"', '\'', ',', '.']))
        .filter(|name| looks_like_file(name) && output.as_deref() != Some(*name));
    let input = source.and_then(|name| {
        let mut file = crate::paths::open_read(workspace, Path::new(name)).ok()?;
        let mut contents = String::new();
        file.read_to_string(&mut contents).ok()?;
        Some(contents)
    });
    let answer = text.trim();
    let answer = answer.strip_prefix("open:").unwrap_or(answer).trim();
    let fields = !answer.is_empty() && answer.lines().count() == 1;
    let factual = input.as_deref().is_some_and(|input| {
        let mut open = input
            .lines()
            .filter_map(|line| line.trim().strip_prefix("open:"))
            .map(str::trim);
        open.next() == Some(answer) && open.next().is_none()
    });
    json!({
        "ok": fields && factual,
        "fields": fields,
        "facts": factual,
        "required": ["the answer must match the single open item in the named input"]
    })
}

fn remaining_faults(log: &str) -> Vec<String> {
    let mut open: Vec<(String, String)> = Vec::new();
    for line in log.lines() {
        let body = strip_stamp(line);
        if body.is_empty() {
            continue;
        }
        let lower = body.to_ascii_lowercase();
        let component = lower.split_whitespace().next().unwrap_or("").to_string();
        if component.is_empty() {
            continue;
        }
        if is_recovery(&lower) {
            open.retain(|(name, _)| name != &component);
        } else if is_fault(&lower) {
            open.retain(|(name, _)| name != &component);
            open.push((component, body.to_string()));
        }
    }
    open.into_iter().map(|(_, phrase)| phrase).collect()
}

fn strip_stamp(line: &str) -> &str {
    let line = line.trim();
    if let Some((first, rest)) = line.split_once(char::is_whitespace) {
        if first
            .chars()
            .all(|ch| ch.is_ascii_digit() || ch == ':' || ch == '.')
        {
            return rest.trim();
        }
    }
    line
}

fn is_recovery(line: &str) -> bool {
    line.contains("recovered") || line.contains("restored") || line.contains("reconnect")
}

fn is_fault(line: &str) -> bool {
    [
        "disconnected",
        "full",
        "seized",
        "failed",
        "failure",
        "lost",
        "jam",
        "clogged",
        "expired",
        "mismatch",
        "stall",
        "ajar",
        "dropped",
        "noisy",
        "overshoot",
        "opened",
        "fault",
        "error",
    ]
    .iter()
    .any(|word| line.contains(word))
}

fn normalize_report(text: &str) -> String {
    text.replace("\\n", "\n")
}

fn significant_words(text: &str) -> Vec<&str> {
    text.split_whitespace()
        .filter(|word| word.len() > 2)
        .collect()
}

fn cause_matches(cause: &str, fault: &str) -> bool {
    let fault = fault.to_ascii_lowercase();
    fault.contains(cause)
        || cause.contains(&fault)
        || {
            let cause_words = significant_words(cause);
            !cause_words.is_empty() && cause_words.iter().all(|word| fault.contains(word))
        }
        || {
            let fault_words = significant_words(&fault);
            !fault_words.is_empty() && fault_words.iter().all(|word| cause.contains(word))
        }
}

fn log_name(prompt: &str) -> Option<String> {
    prompt.split_whitespace().find_map(|word| {
        let name = word
            .trim_matches(|ch: char| {
                !ch.is_ascii_alphanumeric() && ch != '.' && ch != '-' && ch != '_'
            })
            .trim_end_matches('.');
        if name.ends_with(".log") && looks_like_file(name) {
            Some(name.to_string())
        } else {
            None
        }
    })
}

fn recovered_issues(log: &str) -> Vec<String> {
    let mut open: Vec<(String, String)> = Vec::new();
    let mut recovered = Vec::new();
    for line in log.lines() {
        let body = strip_stamp(line);
        if body.is_empty() {
            continue;
        }
        let lower = body.to_ascii_lowercase();
        let component = lower.split_whitespace().next().unwrap_or("").to_string();
        if component.is_empty() {
            continue;
        }
        if is_recovery(&lower) {
            if let Some((_, phrase)) = open.iter().find(|(name, _)| name == &component) {
                recovered.push(phrase.clone());
            }
            open.retain(|(name, _)| name != &component);
        } else if is_fault(&lower) {
            open.retain(|(name, _)| name != &component);
            open.push((component, body.to_string()));
        }
    }
    recovered
}

fn claimed_recovered(text: &str) -> Option<String> {
    field_value(text, &["recovered issue", "recovered"])
}

fn claimed_cause(text: &str) -> Option<String> {
    field_value(text, &["unresolved cause", "root cause", "cause"])
}

fn field_value(text: &str, labels: &[&str]) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    for label in labels {
        let marker = format!("{label}:");
        if let Some(at) = lower.find(&marker) {
            let rest = text[at + marker.len()..].trim();
            if let Some(value) = first_field_line(rest) {
                return Some(value);
            }
        }
    }
    let lines: Vec<&str> = text.lines().collect();
    for (index, line) in lines.iter().enumerate() {
        let heading = line
            .trim()
            .trim_end_matches(':')
            .trim()
            .to_ascii_lowercase();
        if labels.iter().any(|label| heading == *label) {
            let rest = lines[index + 1..].join("\n");
            if let Some(value) = first_field_line(rest.trim()) {
                return Some(value);
            }
        }
    }
    None
}

fn first_field_line(rest: &str) -> Option<String> {
    let line = rest
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    let value = line.split(['.', ';']).next().unwrap_or("").trim();
    if value.is_empty() {
        None
    } else {
        Some(value.to_ascii_lowercase())
    }
}

pub fn unverified_successor(home: &Home, context_id: &str) -> Option<String> {
    let dir = home.mind_dir().join("a2a");
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let Ok(raw) = fs::read_to_string(entry.path()) else {
            continue;
        };
        let Ok(task) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        if task.get("contextId").and_then(|value| value.as_str()) != Some(context_id) {
            continue;
        }
        let job = task.get("job").cloned().unwrap_or(json!({}));
        let expected = job
            .get("expected")
            .and_then(|value| value.as_str())
            .unwrap_or("");
        let verified = job
            .get("verified")
            .and_then(|value| value.as_bool())
            .unwrap_or(false);
        if !expected.is_empty() && !verified {
            return task
                .get("id")
                .and_then(|value| value.as_str())
                .map(|value| value.to_string());
        }
    }
    None
}

pub fn verified_count(home: &Home) -> u32 {
    let dir = jobs_dir(home);
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|entry| {
            fs::read_to_string(entry.path())
                .ok()
                .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
                .and_then(|value| value.get("verified").and_then(|item| item.as_bool()))
                .unwrap_or(false)
        })
        .count() as u32
}

fn jobs_dir(home: &Home) -> std::path::PathBuf {
    home.mind_dir().join("jobs")
}

fn save(home: &Home, task_id: &str, record: &Value) -> Result<(), String> {
    let dir = jobs_dir(home);
    fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
    crate::state::write_atomic_bytes(
        &dir.join(format!("{task_id}.json")),
        &serde_json::to_vec_pretty(record).map_err(|err| err.to_string())?,
    )
    .map_err(|err| err.to_string())
}

fn load(home: &Home, task_id: &str) -> Option<Value> {
    let raw = fs::read_to_string(jobs_dir(home).join(format!("{task_id}.json"))).ok()?;
    serde_json::from_str(&raw).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expected_path_reads_write_target() {
        assert_eq!(
            expected_path("Read run-27.log. Write report-27.txt with evidence."),
            Some("report-27.txt".into())
        );
        assert_eq!(expected_path("what can you do"), None);
    }

    fn home() -> crate::state::Home {
        let root = std::env::temp_dir().join(format!(
            "useless-job-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::create_dir_all(root.join("workspace"));
        let _ = fs::create_dir_all(root.join("mind/jobs"));
        crate::state::Home::new(root)
    }

    #[test]
    fn open_job_verification_checks_the_saved_answer() {
        let home = home();
        let workspace = home.workspace_dir();
        let prompt = "Read shift.txt. Write next.txt with only the remaining open job.";
        let source = workspace.join("shift.txt");
        let output = workspace.join("next.txt");
        for (input, answer, verified) in [
            (
                Some("warmup complete\nopen: check pressure\n"),
                "unknown",
                false,
            ),
            (Some("open: check pressure\n"), "check pressure", true),
            (Some("open: check seal\n"), "open: check seal", true),
            (
                Some("open: check seal\nopen: check pressure\n"),
                "check seal",
                false,
            ),
            (None, "check seal", false),
        ] {
            if let Some(input) = input {
                fs::write(&source, input).unwrap();
            } else {
                fs::remove_file(&source).unwrap();
            }
            bind(&home, "handover", prompt, SystemTime::now());
            fs::write(&output, answer).unwrap();
            let result = check(&home, "handover", &workspace, prompt);
            assert_eq!(result["delivered"], true, "{result}");
            assert_eq!(result["verified"], verified, "{result}");
        }
    }

    #[test]
    fn leftover_and_missing_and_valid_and_unknown_reports() {
        let home = home();
        let workspace = home.workspace_dir();
        let prompt = "Read run-27.log. Write report-27.txt with evidence.";
        fs::write(
            workspace.join("run-27.log"),
            "disk full\ncamera recovered\n",
        )
        .unwrap();
        fs::write(workspace.join("report-27.txt"), "old report\n").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1100));
        bind(&home, "t-stale", prompt, SystemTime::now());
        let stale = check(&home, "t-stale", &workspace, prompt);
        assert_eq!(stale["verified"], false);
        assert_eq!(stale["reason"], "stale deliverable");

        let missing_prompt = "Write absent-report.txt with evidence.";
        bind(&home, "t-missing", missing_prompt, SystemTime::now());
        let missing = check(&home, "t-missing", &workspace, missing_prompt);
        assert_eq!(missing["reason"], "missing deliverable");

        fs::write(
            workspace.join("report-27.txt"),
            "cause: disk full\ncamera recovered\n",
        )
        .unwrap();
        bind(&home, "t-ok", prompt, SystemTime::now());
        let ok = check(&home, "t-ok", &workspace, prompt);
        assert_eq!(ok["verified"], true, "{ok}");
        assert_eq!(ok["scores"]["delivery"], true, "{ok}");
        assert_eq!(ok["scores"]["fields"], true, "{ok}");
        assert_eq!(ok["scores"]["facts"], true, "{ok}");

        fs::write(
            workspace.join("run-27.log"),
            "02:12 camera disconnected\n02:13 camera restored\n02:16 disk full while saving\n",
        )
        .unwrap();
        fs::write(
            workspace.join("report-27.txt"),
            "cause: camera disconnected\n02:12 camera disconnected\n02:13 camera restored\n02:16 disk full while saving\n",
        )
        .unwrap();
        bind(&home, "t-quoted", prompt, SystemTime::now());
        let quoted = check(&home, "t-quoted", &workspace, prompt);
        assert_eq!(quoted["verified"], false, "{quoted}");
        assert_eq!(quoted["scores"]["delivery"], true, "{quoted}");
        assert_eq!(quoted["scores"]["facts"], false, "{quoted}");

        fs::write(
            workspace.join("report-27.txt"),
            "cause: gpu melted\nquoted every line\n",
        )
        .unwrap();
        bind(&home, "t-wrong", prompt, SystemTime::now());
        let wrong = check(&home, "t-wrong", &workspace, prompt);
        assert_eq!(wrong["verified"], false, "{wrong}");

        let unknown_prompt =
            "Read missing.log. Write report-unknown.txt. There is no recorded cause.";
        fs::write(workspace.join("report-unknown.txt"), "unknown\n").unwrap();
        bind(&home, "t-unknown", unknown_prompt, SystemTime::now());
        let unknown = check(&home, "t-unknown", &workspace, unknown_prompt);
        assert_eq!(unknown["verified"], true, "{unknown}");

        let reverse = "Read reverse.log. Write report-reverse.txt with evidence.";
        fs::write(
            workspace.join("reverse.log"),
            "disk recovered\ncamera stayed disconnected\n",
        )
        .unwrap();
        fs::write(
            workspace.join("report-reverse.txt"),
            "cause: camera stayed disconnected\n",
        )
        .unwrap();
        bind(&home, "t-rev", reverse, SystemTime::now());
        let reversed = check(&home, "t-rev", &workspace, reverse);
        assert_eq!(reversed["verified"], true, "{reversed}");
        fs::write(
            workspace.join("report-reverse.txt"),
            "cause: disk recovered\ncamera stayed disconnected\n",
        )
        .unwrap();
        bind(&home, "t-rev-wrong", reverse, SystemTime::now());
        let reverse_wrong = check(&home, "t-rev-wrong", &workspace, reverse);
        assert_eq!(reverse_wrong["verified"], false, "{reverse_wrong}");

        fs::write(
            workspace.join("run-27.log"),
            "02:12 camera disconnected\n02:13 camera restored\n02:16 disk full while saving\n02:17 abort\n",
        )
        .unwrap();
        fs::write(
            workspace.join("report-27.txt"),
            "evidence: camera restored then disk full\nunresolved cause: disk full while saving\nrecovered issue: None\nuncertainty: none\n",
        )
        .unwrap();
        bind(&home, "t-recovered-none", prompt, SystemTime::now());
        let recovered_none = check(&home, "t-recovered-none", &workspace, prompt);
        assert_eq!(recovered_none["verified"], false, "{recovered_none}");
        assert_eq!(recovered_none["scores"]["facts"], false, "{recovered_none}");

        fs::write(
            workspace.join("report-27.txt"),
            "evidence: \\n- 02:12 camera disconnected\\n- 02:13 camera restored\\n- 02:16 disk full while saving\\n\\nunresolved cause: Disk full while saving caused the test to abort.\\n\\nrecovered issue: The camera was disconnected at 02:12 and restored at 02:13.\\n\\nuncertainty: the saved file is unnamed.\\n",
        )
        .unwrap();
        bind(&home, "t-escaped-live", prompt, SystemTime::now());
        let escaped_live = check(&home, "t-escaped-live", &workspace, prompt);
        assert_eq!(escaped_live["verified"], true, "{escaped_live}");
        assert_eq!(escaped_live["scores"]["facts"], true, "{escaped_live}");

        fs::write(
            workspace.join("report-27.txt"),
            "RUN 27 REPORT\n\nEVIDENCE\n- 02:12 camera disconnected\n- 02:13 camera restored\n- 02:16 disk full while saving\n\nUNRESOLVED CAUSE\nThe run aborted because the disk was full while saving.\n\nRECOVERED ISSUE\nCamera was disconnected at 02:12 but restored by 02:13.\n\nUNCERTAINTY\nThe log is incomplete about why the disk filled.\n",
        )
        .unwrap();
        bind(&home, "t-heading-live", prompt, SystemTime::now());
        let heading_live = check(&home, "t-heading-live", &workspace, prompt);
        assert_eq!(heading_live["verified"], true, "{heading_live}");
        assert_eq!(heading_live["scores"]["facts"], true, "{heading_live}");

        fs::write(
            workspace.join("report-27.txt"),
            "UNRESOLVED CAUSE\nDisk full while saving.\n\nRECOVERED ISSUE\nNone\n",
        )
        .unwrap();
        bind(&home, "t-heading-none", prompt, SystemTime::now());
        let heading_none = check(&home, "t-heading-none", &workspace, prompt);
        assert_eq!(heading_none["verified"], false, "{heading_none}");
        let _ = fs::remove_dir_all(&home.root);
    }
}
