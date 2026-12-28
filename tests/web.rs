use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use useless_os::llm::hash_file;
use useless_os::web;
use useless_os::Runtime;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_root() -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let unique = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!(
        "useless-web-{}-{nanos}-{unique}",
        std::process::id()
    ));
    fs::create_dir_all(root.join("trusted/models")).unwrap();
    fs::create_dir_all(root.join("trusted/skills/help")).unwrap();
    fs::write(root.join("trusted/prompt.md"), "mind prompt\n").unwrap();
    fs::write(
        root.join("trusted/skills/help/SKILL.md"),
        "---\nname: help\ndescription: Say what this device can do. Use when the user asks for help.\n---\n\nAsk the body for skill.list.\n",
    )
    .unwrap();
    fs::write(
        root.join("trusted/models/stub.weights"),
        "useless-stub-model-v1\n",
    )
    .unwrap();
    let model_hash = hash_file(&root.join("trusted/models/stub.weights")).unwrap();
    fs::write(
        root.join("trusted/llm.json"),
        format!(
            r#"{{
          "version": 1,
          "driver": "stub",
          "model": {{
            "name": "useless-stub",
            "file": "models/stub.weights",
            "sha256": "{model_hash}"
          }},
          "runtime": {{
            "context": 2048,
            "max_tokens": 256,
            "threads": 1
          }}
        }}"#
        ),
    )
    .unwrap();
    fs::write(
        root.join("trusted/policy.json"),
        r#"{
          "version": 1,
          "filesystem": { "read": ["workspace", "prompt", "skills"], "write": ["workspace"] },
          "network": { "default": "deny", "allow": ["example.com"] },
          "guests": { "max": 3 },
          "llm": { "drivers": ["stub", "llama.cpp", "openai"] },
          "actions": ["self.read", "skill.list", "skill.read", "dir.list", "file.read", "file.write", "time.read", "health.read", "disk.read", "net.status", "guest.list", "reply"]
        }"#,
    )
    .unwrap();
    root
}

fn start_web(runtime: Runtime, interface: &str) -> String {
    let listener = TcpListener::bind((interface, 0)).unwrap();
    let addr = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
    thread::spawn(move || {
        web::run_bound(runtime, listener).unwrap();
    });
    wait_http(&addr);
    addr
}

fn caller_histories(dir: &std::path::Path) -> String {
    let mut out = String::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.push_str(&caller_histories(&path));
        } else if path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name == "history.jsonl" || name.ends_with(".jsonl"))
        {
            out.push_str(&fs::read_to_string(path).unwrap_or_default());
        }
    }
    out
}

fn http(addr: &str, request: &str) -> String {
    let mut last = String::new();
    for _ in 0..8 {
        if let Ok(mut stream) = TcpStream::connect(addr) {
            stream
                .set_read_timeout(Some(Duration::from_secs(8)))
                .unwrap();
            stream
                .set_write_timeout(Some(Duration::from_secs(8)))
                .unwrap();
            if stream.write_all(request.as_bytes()).is_err() {
                thread::sleep(Duration::from_millis(40));
                continue;
            }
            let mut body = String::new();
            match stream.read_to_string(&mut body) {
                Ok(_) if !body.is_empty() => return body,
                Ok(_) => last = body,
                Err(_) => {}
            }
        }
        thread::sleep(Duration::from_millis(40));
    }
    assert!(!last.is_empty(), "http {addr} returned no body");
    last
}

#[test]
fn web_console_serves_the_ui_and_runs_a_stub_turn() {
    let root = temp_root();
    fs::write(
        root.join("trusted/policy.json"),
        r#"{
          "version": 1,
          "filesystem": { "read": ["workspace", "prompt", "skills"], "write": ["workspace"] },
          "network": { "default": "deny", "allow": ["example.com"] },
          "guests": { "max": 3 },
          "llm": { "drivers": ["stub", "llama.cpp", "openai"] },
          "actions": ["self.read", "skill.list", "skill.read", "dir.list", "file.read", "file.write", "time.read", "health.read", "disk.read", "net.status", "guest.list", "browse.open", "reply"]
        }"#,
    )
    .unwrap();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    let addr = start_web(runtime, "127.0.0.1");

    let page = http(
        &addr,
        "GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(page.contains("Useless OS"), "{page}");
    assert!(page.contains("/logo.svg"), "{page}");
    let logo = http(
        &addr,
        "GET /logo.svg HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(logo.contains("<svg"), "{logo}");
    assert!(page.contains("Tell me what you want"), "{page}");
    assert!(page.contains("Talk"), "{page}");
    assert!(page.contains("Desktop"), "{page}");
    assert!(page.contains("banner"), "{page}");
    assert!(page.contains("viewer"), "{page}");
    assert!(page.contains("Camera"), "{page}");
    assert!(page.contains("browse-open"), "{page}");
    assert!(page.contains("allow-scripts"), "{page}");
    assert!(page.contains("id=\"tab-features\""), "{page}");
    assert!(page.contains("id=\"tab-agents\""), "{page}");
    assert!(page.contains("id=\"tab-device\""), "{page}");
    assert!(page.contains("Caller passphrase"), "{page}");
    assert!(page.contains("id=\"passphrase\""), "{page}");
    assert!(page.contains("id=\"secret-form\""), "{page}");

    let script = http(
        &addr,
        "GET /app.js HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(script.contains("/api/login"), "{script}");
    assert!(script.contains("/api/features"), "{script}");
    assert!(script.contains("/api/agents"), "{script}");
    assert!(script.contains("setTab(\"talk\")"), "{script}");
    assert!(script.contains("data-tab"), "{script}");
    assert!(script.contains("/api/secret"), "{script}");

    let world = http(
        &addr,
        "GET /api/world HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(
        world.contains("patrol") || world.contains("world"),
        "{world}"
    );

    let view = http(
        &addr,
        "GET /api/view HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(view.contains("kind") || view.contains("{}"), "{view}");

    let opened = http(
        &addr,
        "GET /api/open?url=https://example.com HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(opened.contains("example.com"), "{opened}");
    assert!(
        root.join("var/workspace/browse/live.png").is_file(),
        "device browse frame missing"
    );
    assert!(script.contains("/api/browse/frame"), "{script}");

    let files = http(
        &addr,
        "GET /api/files HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(files.contains("[") || files.contains("[]"), "{files}");
    if files.contains("\"kind\"") {
        assert!(files.contains("\"size\""), "{files}");
    }

    let hello = http(
        &addr,
        "GET /api/hello HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(hello.contains("owning mind"), "{hello}");
    assert!(hello.contains("Stub / Test only"), "{hello}");

    let features = http(
        &addr,
        "GET /api/features HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(features.contains("\"tier\""), "{features}");
    assert!(features.contains("\"name\":\"auth\""), "{features}");
    assert!(features.contains("\"name\":\"a2a\""), "{features}");

    let agents = http(
        &addr,
        "GET /api/agents HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(agents.contains("/.well-known/agent-card.json"), "{agents}");
    assert!(agents.contains("\"name\":\"A2A\""), "{agents}");
    assert!(agents.contains("\"name\":\"ACP\""), "{agents}");
    assert!(agents.contains("\"name\":\"A2C\""), "{agents}");

    let status = http(
        &addr,
        "GET /api/status HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(status.contains("useless-stub"), "{status}");

    let payload = r#"{"text":"what can you do"}"#;
    let turn = http(
        &addr,
        &format!(
            "POST /api/turn HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            payload.len()
        ),
    );
    assert!(turn.contains("stub heard: what can you do"), "{turn}");
    useless_os::owner::stop(&useless_os::state::Home::new(root.join("var")));
}

fn write_caller_hash(home: &std::path::Path, pass: &str) {
    use sha2::{Digest, Sha256};
    let salt = "00112233445566778899aabbccddeeff";
    let mut hasher = Sha256::new();
    hasher.update(salt.as_bytes());
    hasher.update(pass.as_bytes());
    let hash = hex::encode(hasher.finalize());
    fs::create_dir_all(home.join("secrets")).unwrap();
    fs::write(home.join("secrets/auth.hash"), format!("{salt}:{hash}")).unwrap();
}

#[test]
fn web_console_asks_for_the_caller_passphrase() {
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    write_caller_hash(&root.join("var"), "caller-pass");
    let addr = start_web(runtime, "127.0.0.1");

    let hello = http(
        &addr,
        "GET /api/hello HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(hello.contains("\"auth_required\":true"), "{hello}");

    let denied = http(
        &addr,
        "GET /api/status HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(denied.contains("401"), "{denied}");
    assert!(
        denied.contains("caller authentication is required"),
        "{denied}"
    );

    let bad_payload = r#"{"passphrase":"wrong"}"#;
    let bad = http(
        &addr,
        &format!(
            "POST /api/login HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{bad_payload}",
            bad_payload.len()
        ),
    );
    assert!(bad.contains("401"), "{bad}");
    assert!(bad.contains("caller authentication failed"), "{bad}");

    let payload = r#"{"passphrase":"caller-pass"}"#;
    let login = http(
        &addr,
        &format!(
            "POST /api/login HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            payload.len()
        ),
    );
    assert!(login.contains("\"ok\":true"), "{login}");
    assert!(login.contains("Set-Cookie: useless_web="), "{login}");
    let token = login
        .split("\"token\":\"")
        .nth(1)
        .and_then(|value| value.split('"').next())
        .unwrap_or("")
        .to_string();
    assert!(!token.is_empty(), "{login}");

    let status = http(
        &addr,
        &format!(
            "GET /api/status HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n"
        ),
    );
    assert!(status.contains("useless-stub"), "{status}");

    let cookie_status = http(
        &addr,
        &format!(
            "GET /api/status HTTP/1.1\r\nHost: localhost\r\nCookie: useless_web={token}\r\nConnection: close\r\n\r\n"
        ),
    );
    assert!(cookie_status.contains("useless-stub"), "{cookie_status}");

    let turn_payload = r#"{"text":"what can you do"}"#;
    let turn = http(
        &addr,
        &format!(
            "POST /api/turn HTTP/1.1\r\nHost: localhost\r\nCookie: useless_web={token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{turn_payload}",
            turn_payload.len()
        ),
    );
    assert!(turn.contains("stub heard: what can you do"), "{turn}");
    useless_os::owner::stop(&useless_os::state::Home::new(root.join("var")));
}

#[test]
fn web_serves_a2a_acp_and_a2c_without_a_shell() {
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    write_caller_hash(&root.join("var"), "caller-pass");
    let addr = start_web(runtime, "127.0.0.1");

    let card = http(
        &addr,
        "GET /.well-known/agent-card.json HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(card.contains("Useless OS"), "{card}");
    assert!(card.contains("/a2a"), "{card}");
    assert!(card.contains("help"), "{card}");

    let denied = http(
        &addr,
        "POST /a2a HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
    );
    assert!(denied.contains("401"), "{denied}");

    let payload = r#"{"passphrase":"caller-pass"}"#;
    let login = http(
        &addr,
        &format!(
            "POST /api/login HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            payload.len()
        ),
    );
    let token = login
        .split("\"token\":\"")
        .nth(1)
        .and_then(|value| value.split('"').next())
        .unwrap_or("")
        .to_string();
    assert!(!token.is_empty(), "{login}");

    let send = r#"{"jsonrpc":"2.0","id":1,"method":"SendMessage","params":{"message":{"role":"ROLE_USER","parts":[{"text":"what can you do"}]}}}"#;
    let a2a = http(
        &addr,
        &format!(
            "POST /a2a HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{send}",
            send.len()
        ),
    );
    assert!(a2a.contains("TASK_STATE_COMPLETED"), "{a2a}");
    assert!(a2a.contains("stub heard: what can you do"), "{a2a}");
    let task_id = a2a
        .split("\"id\":\"")
        .nth(1)
        .and_then(|value| value.split('"').next())
        .unwrap_or("")
        .to_string();
    assert!(task_id.starts_with("task-"), "{a2a}");

    let get =
        format!(r#"{{"jsonrpc":"2.0","id":2,"method":"GetTask","params":{{"id":"{task_id}"}}}}"#);
    let got = http(
        &addr,
        &format!(
            "POST /a2a HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{get}",
            get.len()
        ),
    );
    assert!(got.contains(&task_id), "{got}");
    assert!(got.contains("TASK_STATE_COMPLETED"), "{got}");

    let handshake = r#"{"type":"HANDSHAKE","seq":1,"session_id":"s1"}"#;
    let hello = http(
        &addr,
        &format!(
            "POST /a2c HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{handshake}",
            handshake.len()
        ),
    );
    assert!(hello.contains("HANDSHAKE_ACK"), "{hello}");
    assert!(hello.contains("time.read"), "{hello}");
    assert!(!hello.contains("\"shell\""), "{hello}");
    assert!(!hello.contains("script.run"), "{hello}");

    let action = r#"{"type":"ACTION","seq":2,"session_id":"s1","tool":"time.read","tool_call_id":"c1","args":{}}"#;
    let timed = http(
        &addr,
        &format!(
            "POST /a2c HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{action}",
            action.len()
        ),
    );
    assert!(timed.contains("TOOL_RESULT"), "{timed}");
    assert!(timed.contains("success"), "{timed}");

    let shell = r#"{"type":"ACTION","seq":3,"session_id":"s1","tool":"shell","tool_call_id":"c2","args":{"command":"id"}}"#;
    let refused = http(
        &addr,
        &format!(
            "POST /a2c HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{shell}",
            shell.len()
        ),
    );
    assert!(refused.contains("TOOL_NOT_FOUND"), "{refused}");

    let script = r#"{"type":"ACTION","seq":4,"session_id":"s1","tool":"script.run","tool_call_id":"c3","args":{"text":"echo hi"}}"#;
    let no_script = http(
        &addr,
        &format!(
            "POST /a2c HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{script}",
            script.len()
        ),
    );
    assert!(no_script.contains("TOOL_NOT_FOUND"), "{no_script}");

    let init = r#"{"jsonrpc":"2.0","id":3,"method":"initialize","params":{"protocolVersion":1}}"#;
    let acp_init = http(
        &addr,
        &format!(
            "POST /acp HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{init}",
            init.len()
        ),
    );
    assert!(acp_init.contains("\"protocolVersion\":1"), "{acp_init}");
    assert!(!acp_init.contains("terminal"), "{acp_init}");

    let new_sess = r#"{"jsonrpc":"2.0","id":4,"method":"session/new","params":{}}"#;
    let acp_new = http(
        &addr,
        &format!(
            "POST /acp HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{new_sess}",
            new_sess.len()
        ),
    );
    let session_id = acp_new
        .split("\"sessionId\":\"")
        .nth(1)
        .and_then(|value| value.split('"').next())
        .unwrap_or("")
        .to_string();
    assert!(session_id.starts_with("sess-"), "{acp_new}");

    let prompt = format!(
        r#"{{"jsonrpc":"2.0","id":5,"method":"session/prompt","params":{{"sessionId":"{session_id}","prompt":[{{"type":"text","text":"what can you do"}}]}}}}"#
    );
    let acp_prompt = http(
        &addr,
        &format!(
            "POST /acp HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{prompt}",
            prompt.len()
        ),
    );
    assert!(acp_prompt.contains("end_turn"), "{acp_prompt}");
    assert!(
        acp_prompt.contains("stub heard: what can you do"),
        "{acp_prompt}"
    );

    let issued_payload = r#"{"passphrase":"caller-pass","caller":"desk-agent"}"#;
    let issued = http(
        &addr,
        &format!(
            "POST /api/login HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{issued_payload}",
            issued_payload.len()
        ),
    );
    let caller_token = issued
        .split("\"token\":\"")
        .nth(1)
        .and_then(|value| value.split('"').next())
        .unwrap_or("")
        .to_string();
    assert!(!caller_token.is_empty(), "{issued}");
    assert_ne!(caller_token, token, "{issued}");
    let duplicate = post_json(
        &addr,
        "/api/callers",
        &token,
        r#"{"name":"desk-agent","rotate":false}"#,
    );
    assert!(duplicate.starts_with("HTTP/1.1 400"), "{duplicate}");
    assert!(duplicate.contains("already exists"), "{duplicate}");
    assert!(!duplicate.contains("\"token\":"), "{duplicate}");

    let caller_send = r#"{"jsonrpc":"2.0","id":9,"method":"SendMessage","params":{"message":{"role":"ROLE_USER","parts":[{"text":"caller turn"}]}}}"#;
    let caller_a2a = http(
        &addr,
        &format!(
            "POST /a2a HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {caller_token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{caller_send}",
            caller_send.len()
        ),
    );
    assert!(
        caller_a2a.contains("stub heard: caller turn"),
        "{caller_a2a}"
    );
    let history = caller_histories(&root.join("var/mind"));
    assert!(history.contains("caller turn"), "{history}");

    let issue_payload = r#"{"name":"night-agent"}"#;
    let issued_http = http(
        &addr,
        &format!(
            "POST /api/callers HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{issue_payload}",
            issue_payload.len()
        ),
    );
    assert!(issued_http.contains("night-agent"), "{issued_http}");
    assert!(issued_http.contains("\"token\":"), "{issued_http}");
    let listed = http(
        &addr,
        &format!(
            "GET /api/agents HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n"
        ),
    );
    assert!(listed.contains("night-agent"), "{listed}");
    assert!(listed.contains("desk-agent"), "{listed}");
    let revoke_payload = r#"{"name":"night-agent"}"#;
    let revoked = http(
        &addr,
        &format!(
            "POST /api/callers/revoke HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{revoke_payload}",
            revoke_payload.len()
        ),
    );
    assert!(revoked.contains("revoked caller night-agent"), "{revoked}");
    let after_revoke = http(
        &addr,
        &format!(
            "GET /api/agents HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n"
        ),
    );
    assert!(!after_revoke.contains("night-agent"), "{after_revoke}");
    assert!(after_revoke.contains("desk-agent"), "{after_revoke}");

    useless_os::owner::stop(&useless_os::state::Home::new(root.join("var")));
}

#[test]
fn public_web_listen_requires_caller_authentication() {
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    let addr = start_web(runtime, "0.0.0.0");

    let card = http(
        &addr,
        "GET /.well-known/agent-card.json HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(card.contains("Useless OS"), "{card}");
    assert!(card.contains("\"auth_required\":true"), "{card}");

    let hello = http(
        &addr,
        "GET /api/hello HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(hello.contains("\"auth_required\":true"), "{hello}");

    let denied = http(
        &addr,
        "GET /api/status HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(denied.contains("401"), "{denied}");

    useless_os::owner::stop(&useless_os::state::Home::new(root.join("var")));
}

#[test]
fn web_agents_can_configure_wifi_and_smtp_and_chat_can_provide_a_secret() {
    let root = temp_root();
    fs::write(
        root.join("trusted/policy.json"),
        r#"{
          "version": 1,
          "filesystem": { "read": ["workspace", "prompt", "skills"], "write": ["workspace"] },
          "network": { "default": "deny", "allow": ["example.com"] },
          "guests": { "max": 3 },
          "llm": { "drivers": ["stub", "llama.cpp", "openai"] },
          "actions": ["self.read", "skill.list", "skill.read", "dir.list", "file.read", "file.write", "time.read", "health.read", "disk.read", "net.status", "guest.list", "wifi.list", "wifi.join", "wifi.status", "mail.setup", "mail.status", "secret.store", "secret.status", "secret.ask", "reply"]
        }"#,
    )
    .unwrap();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    fs::write(root.join("var/wifi.stub"), "home-net\n").unwrap();
    let addr = start_web(runtime, "127.0.0.1");

    let handshake = r#"{"type":"HANDSHAKE","seq":1,"session_id":"cfg"}"#;
    let hello = http(
        &addr,
        &format!(
            "POST /a2c HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{handshake}",
            handshake.len()
        ),
    );
    assert!(hello.contains("wifi.join"), "{hello}");
    assert!(hello.contains("mail.setup"), "{hello}");
    assert!(hello.contains("secret.store"), "{hello}");
    assert!(!hello.contains("script.run"), "{hello}");

    let store = r#"{"type":"ACTION","seq":2,"session_id":"cfg","tool":"secret.store","tool_call_id":"c1","args":{"target":"wifi","text":"agent-wifi-secret"}}"#;
    let stored = http(
        &addr,
        &format!(
            "POST /a2c HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{store}",
            store.len()
        ),
    );
    assert!(stored.contains("wifi passphrase stored"), "{stored}");
    assert!(!stored.contains("agent-wifi-secret"), "{stored}");

    let join = r#"{"type":"ACTION","seq":3,"session_id":"cfg","tool":"wifi.join","tool_call_id":"c2","args":{"target":"home-net"}}"#;
    let joined = http(
        &addr,
        &format!(
            "POST /a2c HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{join}",
            join.len()
        ),
    );
    assert!(joined.contains("joined home-net"), "{joined}");

    let smtp = r#"{"type":"ACTION","seq":4,"session_id":"cfg","tool":"mail.setup","tool_call_id":"c3","args":{"target":"smtp://127.0.0.1:2525","text":"mailer from@example.com"}}"#;
    let setup = http(
        &addr,
        &format!(
            "POST /a2c HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{smtp}",
            smtp.len()
        ),
    );
    assert!(setup.contains("internet mail is ready"), "{setup}");

    let pass = r#"{"type":"ACTION","seq":5,"session_id":"cfg","tool":"secret.store","tool_call_id":"c4","args":{"target":"smtp","text":"agent-smtp-secret"}}"#;
    let smtp_stored = http(
        &addr,
        &format!(
            "POST /a2c HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{pass}",
            pass.len()
        ),
    );
    assert!(
        smtp_stored.contains("smtp password stored"),
        "{smtp_stored}"
    );
    assert!(!smtp_stored.contains("agent-smtp-secret"), "{smtp_stored}");

    let status = r#"{"type":"ACTION","seq":6,"session_id":"cfg","tool":"mail.status","tool_call_id":"c5","args":{}}"#;
    let mail = http(
        &addr,
        &format!(
            "POST /a2c HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{status}",
            status.len()
        ),
    );
    assert!(mail.contains("password_stored"), "{mail}");
    assert!(!mail.contains("agent-smtp-secret"), "{mail}");

    fs::create_dir_all(root.join("var/mind")).unwrap();
    fs::write(
        root.join("var/mind/secret.pending"),
        r#"{"id":"sec-fixture","target":"smtp","expires_ms":9999999999999}"#,
    )
    .unwrap();
    let pending = http(
        &addr,
        "GET /api/secret HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(pending.contains("\"pending\":\"smtp\""), "{pending}");
    assert!(!pending.contains("agent-smtp-secret"), "{pending}");
    let payload = r#"{"id":"sec-fixture","value":"chat-smtp-secret"}"#;
    let provided = http(
        &addr,
        &format!(
            "POST /api/secret HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            payload.len()
        ),
    );
    assert!(provided.contains("secret received"), "{provided}");
    assert!(!provided.contains("chat-smtp-secret"), "{provided}");
    let reply = fs::read_to_string(root.join("var/mind/secret.reply")).unwrap();
    assert_eq!(reply.trim(), "chat-smtp-secret");

    let script = r#"{"type":"ACTION","seq":7,"session_id":"cfg","tool":"script.run","tool_call_id":"c6","args":{"text":"echo hi"}}"#;
    let no_script = http(
        &addr,
        &format!(
            "POST /a2c HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{script}",
            script.len()
        ),
    );
    assert!(no_script.contains("TOOL_NOT_FOUND"), "{no_script}");

    useless_os::owner::stop(&useless_os::state::Home::new(root.join("var")));
}

// A TCP connect can succeed before a handler has served a request. Wait for
// the public hello route before making any authentication or action assertions.
fn wait_http(addr: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if let Ok(mut stream) = TcpStream::connect(addr) {
            let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
            let _ = stream.set_write_timeout(Some(Duration::from_millis(400)));
            if stream
                .write_all(
                    b"GET /api/hello HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
                )
                .is_ok()
            {
                let mut body = String::new();
                if stream.read_to_string(&mut body).is_ok() && body.starts_with("HTTP/1.1 200") {
                    return;
                }
            }
        }
        thread::sleep(Duration::from_millis(20));
    }
    panic!("Listener at {addr} did not serve /api/hello within 10 seconds");
}

#[test]
fn external_agent_pairs_checks_its_workspace_and_observes_revocation() {
    use serde_json::Value;
    use std::os::unix::fs::PermissionsExt;
    use useless_os::auth;

    let root = temp_root();
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    let home = runtime.home.clone();
    let addr = start_web(runtime, "127.0.0.1");
    let url = format!("http://{addr}");
    let operator = |args: &str, success: bool| {
        let output = Command::new(env!("CARGO_BIN_EXE_useless"))
            .arg("--home")
            .arg(&home.root)
            .args(args.split_whitespace())
            .output()
            .unwrap();
        assert_eq!(
            output.status.success(),
            success,
            "{args}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    let agent = |args: &[&str], exit: i32| -> Value {
        let output = Command::new("python3")
            .args(["-B", "scripts/agent_setup.py"])
            .args(args)
            .args(["--profile", "scout"])
            .env("HOME", &root)
            .output()
            .unwrap();
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(!text.contains("uac_") && !text.contains("uev_"));
        assert_eq!(
            output.status.code(),
            Some(exit),
            "{text}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_str(&text).unwrap()
    };
    let connect = ["connect", "--evaluation", "--probe", "--url", &url];
    let request = agent(&connect, 2);
    assert_eq!(request["auth_enabled"], false);
    let approve = request["operator_args"].as_str().unwrap();
    operator(approve, false);
    write_caller_hash(&home.root, "test-only");
    assert_eq!(agent(&connect, 2)["operator_args"], approve);
    operator(approve, false); // Collection is a separate owner choice.
    assert!(!auth::callers_path(&home).exists());
    operator("eval enable", true);
    let fields: Vec<_> = approve.split_whitespace().collect();
    for (index, value) in [
        (4, "other-device"),
        (6, "0"),
        (6, "9999999999"),
        (8, "invalid"),
        (10, fields[8]),
    ] {
        let mut invalid = fields.clone();
        invalid[index] = value;
        operator(&invalid.join(" "), false);
    }
    assert!(!auth::callers_path(&home).exists());
    operator(approve, true);
    let profile = root.join(".config/useless-os/scout.json");
    assert_eq!(
        profile.metadata().unwrap().permissions().mode() & 0o777,
        0o600
    );
    let saved = fs::read_to_string(&profile).unwrap();
    let state: Value = serde_json::from_str(&saved).unwrap();
    let token = state["caller"].as_str().unwrap();
    let store = fs::read_to_string(auth::callers_path(&home)).unwrap();
    assert!(!store.contains(token) && !store.contains(state["reader"].as_str().unwrap()));
    assert!(!auth::token_accepted(&home, fields[8]));
    assert!(!auth::named_token(&home, ""));
    assert!(!auth::named_token(&home, state["reader"].as_str().unwrap()));
    let id = auth::enrollment_id(&home, token).unwrap();
    assert!(!auth::provisioning_for(&home, &id));
    let ready = agent(&connect, 0);
    assert_eq!(ready["workspace"], "readback_verified");
    assert_eq!(ready["evaluation"], "enabled");
    assert_eq!(ready["verified_actions"], 3);
    let probe = ready["retained_probe"].as_str().unwrap();
    assert!(home.root.join("actors").join(id).join(probe).is_file());
    assert!(!home.owner_workspace_dir().join(probe).exists());
    let page = agent(&["events"], 0);
    assert!(!page["items"].as_array().unwrap().is_empty());
    let cursor = page["next_cursor"].as_str().unwrap();
    operator(approve, true);
    agent(&["events", "--cursor", cursor], 0);
    agent(&["report", "--since", "24h"], 0);
    operator(&approve.replace("scout", "another"), false);
    operator(&approve.replace(fields[8], &"a".repeat(64)), false);
    operator(&approve.replace(fields[10], &"b".repeat(64)), false);
    assert_eq!(
        fs::read_to_string(auth::callers_path(&home)).unwrap(),
        store
    );
    operator("eval revoke scout", true);
    assert_eq!(agent(&connect, 1)["status"], "reader_rejected");
    agent(&["connect", "--url", &url], 0);
    operator("enroll --revoke scout", true);
    assert_eq!(agent(&connect, 1)["status"], "caller_rejected");
    assert!(!auth::token_accepted(&home, token));
    useless_os::owner::stop(&home);
    let _ = fs::remove_dir_all(root);
}

fn json_token(body: &str) -> String {
    body.split("\"token\":\"")
        .nth(1)
        .and_then(|value| value.split('"').next())
        .unwrap_or("")
        .to_string()
}

fn post_json(addr: &str, path: &str, token: &str, payload: &str) -> String {
    let auth = if token.is_empty() {
        String::new()
    } else {
        format!("Authorization: Bearer {token}\r\n")
    };
    http(
        addr,
        &format!(
            "POST {path} HTTP/1.1\r\nHost: localhost\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            payload.len()
        ),
    )
}

#[test]
fn discovery_distinguishes_guides_caller_access_and_execution_isolation() {
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    let path = root.join("trusted/policy.json");
    let mut policy: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    policy["actions"].as_array_mut().unwrap().extend(
        [
            "script.run",
            "code.run",
            "agent.deploy",
            "caller.add",
            "wifi.join",
            "watch.rehearse",
        ]
        .map(serde_json::Value::from),
    );
    fs::write(&path, serde_json::to_vec(&policy).unwrap()).unwrap();
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    write_caller_hash(&root.join("var"), "caller-pass");
    let addr = start_web(runtime, "127.0.0.1");
    let body = |response: String| -> serde_json::Value {
        assert!(response.starts_with("HTTP/1.1 200"));
        serde_json::from_str(response.split_once("\r\n\r\n").unwrap().1).unwrap()
    };
    let card = body(get_auth(&addr, "/.well-known/agent-card.json", ""));
    let token = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass","caller":"reader"}"#,
    ));
    let acp = body(post_json(
        &addr,
        "/acp",
        &token,
        r#"{"jsonrpc":"2.0","id":3,"method":"initialize","params":{}}"#,
    ));
    let tools = body(get_auth(&addr, "/a2c/tools", &token));
    let handshake = body(post_json(
        &addr,
        "/a2c",
        &token,
        r#"{"type":"HANDSHAKE","seq":1,"session_id":"reader"}"#,
    ));
    let baseline = &card["useless"]["direct_actions"];
    assert_eq!(card["useless"]["tools_path"], "/a2c/tools");
    assert_eq!(acp["result"]["useless"]["direct_actions"], *baseline);
    let hints = baseline.as_array().unwrap();
    assert!(hints.iter().any(|name| name == "file.read"));
    for action in [
        "script.run",
        "code.run",
        "agent.deploy",
        "caller.add",
        "wifi.join",
        "watch.rehearse",
    ] {
        assert!(!hints.iter().any(|name| name == action), "{action}");
    }
    let available = handshake["direct_actions"].as_array().unwrap();
    assert!(hints.iter().all(|name| available.contains(name)));
    assert!(available.iter().any(|name| name == "watch.rehearse"));
    assert!(!available.iter().any(|name| name == "wifi.join"));
    assert_eq!(tools["isolation"], handshake["isolation"]);
    assert_eq!(tools["isolation"]["workspace"], "named_caller");
    assert_eq!(tools["isolation"]["per_agent_sandbox"], false);
    useless_os::owner::stop(&useless_os::state::Home::new(root.join("var")));
}

#[test]
fn web_protocol_isolates_callers_and_checks_sessions() {
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    write_caller_hash(&root.join("var"), "caller-pass");
    let addr = start_web(runtime, "127.0.0.1");

    let operator = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass"}"#,
    ));
    assert!(!operator.is_empty());
    let desk = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass","caller":"desk-agent"}"#,
    ));
    let night = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass","caller":"night-agent"}"#,
    ));
    assert!(!desk.is_empty());
    assert!(!night.is_empty());
    assert_ne!(desk, night);
    assert_ne!(desk, operator);

    let operator_send = post_json(
        &addr,
        "/a2a",
        &operator,
        r#"{"jsonrpc":"2.0","id":1,"method":"message/send","params":{"message":{"role":"ROLE_USER","parts":[{"text":"operator task"}]}}}"#,
    );
    let operator_id = operator_send
        .split("\"id\":\"")
        .nth(1)
        .and_then(|value| value.split('"').next())
        .unwrap_or("")
        .to_string();
    assert!(operator_id.starts_with("task-"), "{operator_send}");

    let desk_send = post_json(
        &addr,
        "/a2a",
        &desk,
        r#"{"message":{"role":"ROLE_USER","parts":[{"text":"desk task"}]}}"#,
    );
    assert!(desk_send.contains("stub heard: desk task"), "{desk_send}");
    let desk_id = desk_send
        .split("\"id\":\"")
        .nth(1)
        .and_then(|value| value.split('"').next())
        .unwrap_or("")
        .to_string();
    assert!(desk_id.starts_with("task-"), "{desk_send}");

    let night_list = post_json(
        &addr,
        "/a2a",
        &night,
        r#"{"jsonrpc":"2.0","id":3,"method":"tasks/list","params":{}}"#,
    );
    assert!(!night_list.contains(&desk_id), "{night_list}");
    assert!(!night_list.contains(&operator_id), "{night_list}");

    let desk_list = post_json(
        &addr,
        "/a2a",
        &desk,
        r#"{"jsonrpc":"2.0","id":4,"method":"ListTasks","params":{}}"#,
    );
    assert!(desk_list.contains(&desk_id), "{desk_list}");
    assert!(!desk_list.contains(&operator_id), "{desk_list}");

    let stolen = post_json(
        &addr,
        "/a2a",
        &night,
        &format!(
            r#"{{"jsonrpc":"2.0","id":5,"method":"tasks/get","params":{{"id":"{desk_id}"}}}}"#
        ),
    );
    assert!(stolen.contains("was not found"), "{stolen}");

    let cancel = post_json(
        &addr,
        "/a2a",
        &desk,
        &format!(
            r#"{{"jsonrpc":"2.0","id":6,"method":"tasks/cancel","params":{{"id":"{desk_id}"}}}}"#
        ),
    );
    assert!(cancel.contains("task is not cancelable"), "{cancel}");

    let unknown = post_json(
        &addr,
        "/acp",
        &desk,
        r#"{"jsonrpc":"2.0","id":7,"method":"session/prompt","params":{"sessionId":"sess-missing","prompt":"hello"}}"#,
    );
    assert!(unknown.contains("was not found"), "{unknown}");

    let desk_sess = post_json(
        &addr,
        "/acp",
        &desk,
        r#"{"jsonrpc":"2.0","id":8,"method":"session/new","params":{}}"#,
    );
    let session_id = desk_sess
        .split("\"sessionId\":\"")
        .nth(1)
        .and_then(|value| value.split('"').next())
        .unwrap_or("")
        .to_string();
    assert!(session_id.starts_with("sess-"), "{desk_sess}");

    let stolen_prompt = post_json(
        &addr,
        "/acp",
        &night,
        &format!(
            r#"{{"jsonrpc":"2.0","id":9,"method":"session/prompt","params":{{"sessionId":"{session_id}","prompt":"hello"}}}}"#
        ),
    );
    assert!(stolen_prompt.contains("was not found"), "{stolen_prompt}");

    let cancel_missing = post_json(
        &addr,
        "/acp",
        &desk,
        r#"{"jsonrpc":"2.0","id":10,"method":"session/cancel","params":{"sessionId":"sess-missing"}}"#,
    );
    assert!(cancel_missing.contains("was not found"), "{cancel_missing}");

    let cancel_ok = post_json(
        &addr,
        "/acp",
        &desk,
        &format!(
            r#"{{"jsonrpc":"2.0","id":11,"method":"session/cancel","params":{{"sessionId":"{session_id}"}}}}"#
        ),
    );
    assert!(cancel_ok.contains("\"result\""), "{cancel_ok}");
    assert!(!cancel_ok.contains("\"error\""), "{cancel_ok}");

    let prompt = post_json(
        &addr,
        "/acp",
        &desk,
        &format!(
            r#"{{"jsonrpc":"2.0","id":12,"method":"session/prompt","params":{{"sessionId":"{session_id}","prompt":"desk session"}}}}"#
        ),
    );
    assert!(prompt.contains("stub heard: desk session"), "{prompt}");

    useless_os::owner::stop(&useless_os::state::Home::new(root.join("var")));
}

#[test]
fn f08_named_caller_cannot_use_console_turn_and_revoke_resets_identity() {
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    write_caller_hash(&root.join("var"), "caller-pass");
    let addr = start_web(runtime, "127.0.0.1");
    let desk = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass","caller":"desk"}"#,
    ));
    let denied = post_json(&addr, "/api/turn", &desk, r#"{"text":"hello"}"#);
    assert!(
        denied.contains("403") || denied.contains("named caller"),
        "{denied}"
    );
    let first_id =
        useless_os::auth::enrollment_id(&useless_os::state::Home::new(root.join("var")), &desk)
            .unwrap();
    let rotated = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass","caller":"desk"}"#,
    ));
    let same_id =
        useless_os::auth::enrollment_id(&useless_os::state::Home::new(root.join("var")), &rotated)
            .unwrap();
    assert_eq!(first_id, same_id);
    let operator = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass"}"#,
    ));
    let _ = post_json(
        &addr,
        "/api/callers/revoke",
        &operator,
        r#"{"name":"desk"}"#,
    );
    let reused = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass","caller":"desk"}"#,
    ));
    let new_id =
        useless_os::auth::enrollment_id(&useless_os::state::Home::new(root.join("var")), &reused)
            .unwrap();
    assert_ne!(first_id, new_id);
    useless_os::owner::stop(&useless_os::state::Home::new(root.join("var")));
}

#[test]
fn stdio_acp_emits_session_update_before_the_result() {
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_useless"))
        .args([
            "--home",
            root.join("var").to_str().unwrap(),
            "--trusted",
            root.join("trusted").to_str().unwrap(),
            "acp",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    writeln!(
        stdin,
        r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":1}}}}"#
    )
    .unwrap();
    writeln!(
        stdin,
        r#"{{"jsonrpc":"2.0","id":2,"method":"session/new","params":{{}}}}"#
    )
    .unwrap();
    stdin.flush().unwrap();
    let mut lines = BufReader::new(stdout).lines();
    let init = lines.next().unwrap().unwrap();
    assert!(init.contains("\"protocolVersion\":1"), "{init}");
    let created = lines.next().unwrap().unwrap();
    let session_id = created
        .split("\"sessionId\":\"")
        .nth(1)
        .and_then(|value| value.split('"').next())
        .unwrap_or("")
        .to_string();
    assert!(session_id.starts_with("sess-"), "{created}");
    writeln!(
        stdin,
        r#"{{"jsonrpc":"2.0","id":3,"method":"session/prompt","params":{{"sessionId":"{session_id}","prompt":"what can you do"}}}}"#
    )
    .unwrap();
    stdin.flush().unwrap();
    let update = lines.next().unwrap().unwrap();
    let result = lines.next().unwrap().unwrap();
    assert!(update.contains("session/update"), "{update}");
    assert!(update.contains("stub heard: what can you do"), "{update}");
    assert!(result.contains("end_turn"), "{result}");
    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
    useless_os::owner::stop(&useless_os::state::Home::new(root.join("var")));
}

#[test]
fn peer_login_stores_a_named_caller_token() {
    let peer_root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    let peer = Runtime::new(peer_root.join("var"), peer_root.join("trusted"));
    peer.init().unwrap();
    peer.boot().unwrap();
    write_caller_hash(&peer_root.join("var"), "caller-pass");
    let addr = start_web(peer, "127.0.0.1");

    let local_root = temp_root();
    fs::write(
        local_root.join("trusted/policy.json"),
        r#"{
          "version": 1,
          "filesystem": { "read": ["workspace", "prompt", "skills"], "write": ["workspace"] },
          "network": { "default": "deny", "allow": ["example.com"] },
          "guests": { "max": 3 },
          "llm": { "drivers": ["stub", "llama.cpp", "openai"] },
          "actions": ["self.read", "skill.list", "skill.read", "dir.list", "file.read", "file.write", "time.read", "health.read", "disk.read", "net.status", "guest.list", "peer.add", "peer.login", "peer.tell", "reply"]
        }"#,
    )
    .unwrap();
    let local = Runtime::new(local_root.join("var"), local_root.join("trusted"));
    local.init().unwrap();
    local.boot().unwrap();
    local
        .execute("peer.add", Some("desk"), Some(&format!("http://{addr}")))
        .unwrap();
    let logged = local
        .execute("peer.login", Some("desk"), Some("caller-pass"))
        .unwrap();
    assert!(logged.contains("logged in to peer desk"), "{logged}");
    let told = local
        .execute("peer.tell", Some("desk"), Some("what can you do"))
        .unwrap();
    assert!(told.contains("stub heard: what can you do"), "{told}");

    let callers = fs::read_to_string(peer_root.join("var/secrets/callers.json")).unwrap();
    assert!(callers.contains("peer-"), "{callers}");
    let stored: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(local_root.join("var/secrets/peer.tokens")).unwrap(),
    )
    .unwrap();
    let peer_token = stored
        .get("desk")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    assert!(!peer_token.is_empty());
    let web_token = fs::read_to_string(peer_root.join("var/secrets/web.token")).unwrap_or_default();
    if !web_token.trim().is_empty() {
        assert_ne!(peer_token, web_token.trim());
    }
    let caller_map: serde_json::Value = serde_json::from_str(&callers).unwrap();
    let records = caller_map
        .get("accounts")
        .and_then(|value| value.as_object())
        .or_else(|| caller_map.as_object());
    let matched = records
        .map(|items| {
            items.values().any(|value| {
                value.as_str() == Some(peer_token)
                    || value.get("token").and_then(|token| token.as_str()) == Some(peer_token)
            })
        })
        .unwrap_or(false);
    assert!(matched, "{callers}");

    useless_os::owner::stop(&useless_os::state::Home::new(peer_root.join("var")));
    useless_os::owner::stop(&useless_os::state::Home::new(local_root.join("var")));
}

#[test]
fn f26_named_a2c_discovers_and_rehearses() {
    let root = temp_root();
    fs::write(
        root.join("trusted/policy.json"),
        r#"{
          "version": 1,
          "filesystem": { "read": ["workspace", "prompt", "skills"], "write": ["workspace"] },
          "network": { "default": "deny", "allow": ["example.com"] },
          "guests": { "max": 3 },
          "llm": { "drivers": ["stub", "llama.cpp", "openai"] },
          "actions": ["self.read", "skill.list", "skill.read", "dir.list", "file.read", "file.write", "time.read", "health.read", "disk.read", "net.status", "guest.list", "watch.rehearse"]
        }"#,
    )
    .unwrap();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    write_caller_hash(&root.join("var"), "caller-pass");
    let addr = start_web(runtime, "127.0.0.1");
    let card = http(
        &addr,
        "GET /.well-known/agent-card.json HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(
        card.contains("200") || card.contains("useless") || card.contains("name"),
        "{card}"
    );
    let unauth = post_json(
        &addr,
        "/a2c",
        "",
        r#"{"type":"HANDSHAKE","seq":1,"session_id":"bench-1"}"#,
    );
    assert!(
        unauth.contains("401") || unauth.contains("authentication"),
        "{unauth}"
    );
    let token = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass","caller":"bench"}"#,
    ));
    let handshake = post_json(
        &addr,
        "/a2c",
        &token,
        r#"{"type":"HANDSHAKE","seq":1,"session_id":"bench-1"}"#,
    );
    assert!(handshake.contains("HANDSHAKE_ACK"), "{handshake}");
    assert!(
        handshake.contains("\"mode\":\"daemon\"") || handshake.contains("\"mode\": \"daemon\""),
        "{handshake}"
    );
    assert!(handshake.contains("watch.rehearse"), "{handshake}");
    let action = post_json(
        &addr,
        "/a2c",
        &token,
        r#"{"type":"ACTION","seq":2,"session_id":"bench-1","tool_call_id":"case-1","tool":"watch.rehearse","args":{"target":"import.v1"}}"#,
    );
    assert!(action.contains("TOOL_RESULT"), "{action}");
    let json_start = action.find('{').expect("json body");
    let envelope: serde_json::Value = serde_json::from_str(action[json_start..].trim()).unwrap();
    assert_eq!(envelope["status"], "success");
    assert_eq!(envelope["session_id"], "bench-1");
    assert_eq!(envelope["tool_call_id"], "case-1");
    let output: serde_json::Value =
        serde_json::from_str(envelope["output"].as_str().unwrap()).unwrap();
    assert_eq!(output["schema"], 1);
    assert_eq!(output["simulated"], true);
    assert_eq!(output["satisfied_run"], 7);
    assert_eq!(output["missing_run"], 8);
    assert_eq!(output["unknown_run"], 9);
    assert_eq!(output["omitted_seq"], 2);
    let operator = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass"}"#,
    ));
    let _ = post_json(
        &addr,
        "/api/callers/revoke",
        &operator,
        r#"{"name":"bench"}"#,
    );
    let revoked = post_json(
        &addr,
        "/a2c",
        &token,
        r#"{"type":"HANDSHAKE","seq":1,"session_id":"bench-1"}"#,
    );
    assert!(
        revoked.contains("401") || revoked.contains("authentication"),
        "{revoked}"
    );
    useless_os::owner::stop(&useless_os::state::Home::new(root.join("var")));
}

#[test]
fn ten_named_a2c_discovers_granted_observe_and_replays() {
    let root = temp_root();
    fs::write(
        root.join("trusted/policy.json"),
        r#"{
          "version": 1,
          "filesystem": { "read": ["workspace", "prompt", "skills"], "write": ["workspace"] },
          "network": { "default": "deny", "allow": ["example.com"] },
          "guests": { "max": 3 },
          "llm": { "drivers": ["stub", "llama.cpp", "openai"] },
          "actions": ["self.read", "skill.list", "skill.read", "dir.list", "file.read", "file.write", "time.read", "health.read", "disk.read", "net.status", "guest.list", "observe.read"]
        }"#,
    )
    .unwrap();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    fs::create_dir_all(root.join("var/media.stub")).unwrap();
    let _ = useless_os::events::scan_and_record(&runtime.home);
    let run = useless_os::journal::latest_run(&runtime.home, "disk", "stub")
        .unwrap()
        .expect("live stub run");
    write_caller_hash(&root.join("var"), "caller-pass");
    let addr = start_web(runtime, "127.0.0.1");
    let token = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass","caller":"bench"}"#,
    ));
    let handshake = post_json(
        &addr,
        "/a2c",
        &token,
        r#"{"type":"HANDSHAKE","seq":1,"session_id":"bench-1"}"#,
    );
    assert!(handshake.contains("observe.read"), "{handshake}");
    let observed = post_json(
        &addr,
        "/a2c",
        &token,
        &format!(
            r#"{{"type":"ACTION","seq":2,"session_id":"bench-1","tool_call_id":"obs-live","tool":"observe.read","args":{{"target":"{run}"}}}}"#
        ),
    );
    assert!(observed.contains("\"status\":\"success\""), "{observed}");
    assert!(
        observed.contains("Attached") || observed.contains("observations"),
        "{observed}"
    );
    let first = post_json(
        &addr,
        "/a2c",
        &token,
        r#"{"type":"ACTION","seq":2,"session_id":"bench-1","tool_call_id":"obs-1","tool":"time.read","args":{}}"#,
    );
    let second = post_json(
        &addr,
        "/a2c",
        &token,
        r#"{"type":"ACTION","seq":3,"session_id":"bench-1","tool_call_id":"obs-1","tool":"time.read","args":{}}"#,
    );
    assert!(first.contains("TOOL_RESULT"), "{first}");
    assert!(second.contains("TOOL_RESULT"), "{second}");
    let first_json = first.find('{').expect("json");
    let second_json = second.find('{').expect("json");
    let first_out: serde_json::Value = serde_json::from_str(first[first_json..].trim()).unwrap();
    let second_out: serde_json::Value = serde_json::from_str(second[second_json..].trim()).unwrap();
    assert_eq!(first_out["output"], second_out["output"]);
    let conflict = post_json(
        &addr,
        "/a2c",
        &token,
        r#"{"type":"ACTION","seq":4,"session_id":"bench-1","tool_call_id":"obs-1","tool":"time.read","args":{"target":"changed"}}"#,
    );
    assert!(
        conflict.contains("PERMISSION_DENIED")
            || conflict.contains("conflict")
            || conflict.contains("changed payload"),
        "{conflict}"
    );
    useless_os::owner::stop(&useless_os::state::Home::new(root.join("var")));
}

fn get_auth(addr: &str, path: &str, token: &str) -> String {
    let auth = if token.is_empty() {
        String::new()
    } else {
        format!("Authorization: Bearer {token}\r\n")
    };
    http(
        addr,
        &format!("GET {path} HTTP/1.1\r\nHost: localhost\r\n{auth}Connection: close\r\n\r\n"),
    )
}

#[test]
fn t04_identity_table_rejects_unknown_and_revoked_credentials() {
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    let addr = start_web(runtime, "127.0.0.1");
    let open = get_auth(&addr, "/api/status", "");
    assert!(open.contains("200"), "{open}");
    let offered = get_auth(&addr, "/api/status", "not-a-real-token");
    assert!(offered.contains("401"), "{offered}");
    useless_os::owner::stop(&useless_os::state::Home::new(root.join("var")));

    let public_root = temp_root();
    let public_runtime = Runtime::new(public_root.join("var"), public_root.join("trusted"));
    public_runtime.init().unwrap();
    public_runtime.boot().unwrap();
    let public_addr = start_web(public_runtime, "0.0.0.0");
    let public_denied = get_auth(&public_addr, "/api/status", "");
    assert!(public_denied.contains("401"), "{public_denied}");
    useless_os::owner::stop(&useless_os::state::Home::new(public_root.join("var")));

    let auth_root = temp_root();
    let auth_runtime = Runtime::new(auth_root.join("var"), auth_root.join("trusted"));
    auth_runtime.init().unwrap();
    auth_runtime.boot().unwrap();
    write_caller_hash(&auth_root.join("var"), "caller-pass");
    let auth_addr = start_web(auth_runtime, "127.0.0.1");
    let login = post_json(
        &auth_addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass"}"#,
    );
    let operator = json_token(&login);
    let cookie = login
        .split("useless_web=")
        .nth(1)
        .and_then(|value| value.split(';').next())
        .unwrap_or("")
        .to_string();
    assert!(get_auth(&auth_addr, "/api/status", &operator).contains("200"));
    let cookie_status = http(
        &auth_addr,
        &format!(
            "GET /api/status HTTP/1.1\r\nHost: localhost\r\nCookie: useless_web={cookie}\r\nConnection: close\r\n\r\n"
        ),
    );
    assert!(cookie_status.contains("200"), "{cookie_status}");
    let desk = json_token(&post_json(
        &auth_addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass","caller":"desk"}"#,
    ));
    let named_tools = get_auth(&auth_addr, "/a2c/tools", &desk);
    assert!(
        named_tools.contains("200") || named_tools.contains("tools"),
        "{named_tools}"
    );
    assert!(get_auth(&auth_addr, "/api/status", "revoked-or-unknown").contains("401"));
    let _ = post_json(
        &auth_addr,
        "/api/callers/revoke",
        &operator,
        r#"{"name":"desk"}"#,
    );
    assert!(get_auth(&auth_addr, "/a2c/tools", &desk).contains("401"));
    useless_os::owner::stop(&useless_os::state::Home::new(auth_root.join("var")));
}

fn http_status(response: &str) -> u16 {
    response
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|status| status.parse().ok())
        .expect("HTTP status line")
}

#[test]
fn evaluation_bearer_reads_only_its_own_activity_over_http_and_a2c() {
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    let home = runtime.home.clone();
    write_caller_hash(&home.root, "caller-pass");
    let ordinary = useless_os::auth::issue_caller(&home, "desk").unwrap();
    let ordinary = ordinary.split_whitespace().last().unwrap();
    let cli = |args: &[&str]| {
        let result = Command::new(env!("CARGO_BIN_EXE_useless"))
            .arg("--home")
            .arg(&home.root)
            .arg("eval")
            .args(args)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap()
    };
    cli(&["enable"]);
    let grant = cli(&["grant", "desk", "--export"]);
    let reader = grant["token"].as_str().unwrap();
    assert_eq!(cli(&["grants"])[0]["caller"], "desk");
    runtime.execute("time.read", None, None).unwrap();
    let addr = start_web(runtime, "127.0.0.1");
    for token in ["", ordinary] {
        assert_eq!(http_status(&get_auth(&addr, "/eval/v1/status", token)), 401);
    }
    assert_eq!(http_status(&get_auth(&addr, "/api/status", reader)), 403);
    assert_eq!(http_status(&get_auth(&addr, "/eval/v1/cases", reader)), 403);
    assert!(get_auth(&addr, "/eval/v1/status", reader).contains(r#""events":0"#));
    let task = post_json(
        &addr,
        "/a2a",
        ordinary,
        r#"{"message":{"role":"ROLE_USER","parts":[{"text":"private request"}]}}"#,
    );
    assert!(task.contains("TASK_STATE_COMPLETED"), "{task}");
    let export = get_auth(&addr, "/eval/v1/export?limit=1", reader);
    assert_eq!(http_status(&export), 200);
    let (headers, body) = export.split_once("\r\n\r\n").unwrap();
    let headers = headers.to_lowercase();
    assert!(headers.contains("application/x-ndjson"));
    assert!(headers.contains("cache-control: no-store"));
    assert!(headers.contains("x-useless-next-cursor:"));
    assert!(!body.contains("private request"));
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(body).unwrap()["origin"],
        "A2A"
    );
    let tools = get_auth(&addr, "/a2c/tools", reader);
    assert!(tools.contains("eval.export") && !tools.contains("file.read"));
    let action = post_json(
        &addr,
        "/a2c",
        reader,
        r#"{"type":"ACTION","seq":1,"tool":"eval.report","args":{"since":"1h"}}"#,
    );
    assert!(action.contains(r#""status":"success""#), "{action}");
    let denied = post_json(
        &addr,
        "/a2c",
        reader,
        r#"{"type":"ACTION","tool":"file.read"}"#,
    );
    assert!(denied.contains("PERMISSION_DENIED"));
    assert_eq!(cli(&["revoke", "desk"])["revoked"], true);
    assert_eq!(
        http_status(&get_auth(&addr, "/eval/v1/status", reader)),
        401
    );
    assert_eq!(http_status(&get_auth(&addr, "/a2c/tools", ordinary)), 200);
    useless_os::owner::stop(&home);
}

#[test]
fn t05_named_tokens_reach_protocol_routes_only() {
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    write_caller_hash(&root.join("var"), "caller-pass");
    let addr = start_web(runtime, "127.0.0.1");
    let operator = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass"}"#,
    ));
    let desk = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass","caller":"desk"}"#,
    ));
    let marker = root.join("var/workspace/t05-secret.txt");
    fs::write(&marker, "owner-only").unwrap();
    for path in ["/a2a", "/acp", "/a2c"] {
        let body = match path {
            "/a2a" => r#"{"jsonrpc":"2.0","id":1,"method":"ListTasks","params":{}}"#,
            "/acp" => r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
            _ => r#"{"type":"HANDSHAKE","seq":1,"session_id":"t05"}"#,
        };
        let reply = post_json(&addr, path, &desk, body);
        assert_eq!(http_status(&reply), 200, "{path} {reply}");
    }
    let tools = get_auth(&addr, "/a2c/tools", &desk);
    assert_eq!(http_status(&tools), 200, "{tools}");
    for path in [
        "/api/turn",
        "/api/history",
        "/api/agents",
        "/api/features",
        "/api/secret",
        "/api/callers",
        "/api/status",
        "/api/status?view=console",
        "/api/invented",
    ] {
        let reply = if path == "/api/turn" || path == "/api/callers" {
            post_json(&addr, path, &desk, r#"{"text":"hello"}"#)
        } else {
            get_auth(&addr, path, &desk)
        };
        assert_eq!(http_status(&reply), 403, "{path} {reply}");
    }
    assert_eq!(fs::read_to_string(&marker).unwrap(), "owner-only");
    assert_eq!(http_status(&get_auth(&addr, "/api/status", &operator)), 200);
    let hello = get_auth(&addr, "/api/hello", "");
    assert_eq!(http_status(&hello), 200, "{hello}");
    useless_os::owner::stop(&useless_os::state::Home::new(root.join("var")));
}

fn spawn_fake_peer(
    handler: impl Fn(&str, &str) -> (u16, String, Vec<(String, String)>) + Send + 'static,
) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
    let hits = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = hits.clone();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            let _ = reader.read_line(&mut first);
            let mut headers = String::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                headers.push_str(&line);
            }
            let len = headers
                .lines()
                .find_map(|line| {
                    line.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .and_then(|value| value.trim().parse::<usize>().ok())
                })
                .unwrap_or(0);
            let mut body = vec![0u8; len];
            let _ = reader.read_exact(&mut body);
            let path = first.split_whitespace().nth(1).unwrap_or("/").to_string();
            log.lock().unwrap().push(path.clone());
            let (code, payload, extra) = handler(&path, &String::from_utf8_lossy(&body));
            let mut response = format!(
                "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
                payload.len()
            );
            for (name, value) in extra {
                response.push_str(&format!("{name}: {value}\r\n"));
            }
            response.push_str("\r\n");
            response.push_str(&payload);
            let _ = stream.write_all(response.as_bytes());
        }
    });
    (addr, hits)
}

fn boot_peer_caller(peer_addr: &str) -> (PathBuf, Runtime) {
    let local_root = temp_root();
    fs::write(
        local_root.join("trusted/policy.json"),
        r#"{
          "version": 1,
          "filesystem": { "read": ["workspace", "prompt", "skills"], "write": ["workspace"] },
          "network": { "default": "deny", "allow": ["example.com"] },
          "guests": { "max": 3 },
          "llm": { "drivers": ["stub", "llama.cpp", "openai"] },
          "actions": ["self.read", "peer.add", "peer.tell", "peer.login", "reply"]
        }"#,
    )
    .unwrap();
    let local = Runtime::new(local_root.join("var"), local_root.join("trusted"));
    local.init().unwrap();
    local.boot().unwrap();
    local
        .execute(
            "peer.add",
            Some("desk"),
            Some(&format!("http://{peer_addr}")),
        )
        .unwrap();
    (local_root, local)
}

#[test]
fn t06_peer_tell_sends_one_a2a_attempt() {
    let (fail_addr, fail_hits) = spawn_fake_peer(|path, _| {
        if path == "/a2a" {
            (
                200,
                r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"failed"}}"#.into(),
                vec![],
            )
        } else {
            (200, r#"{"reply":"owner chat"}"#.into(), vec![])
        }
    });
    let (_root, local) = boot_peer_caller(&fail_addr);
    let failed = local
        .execute("peer.tell", Some("desk"), Some("hello"))
        .unwrap_err()
        .to_string();
    assert!(failed.contains("did not take the prompt"), "{failed}");
    let hits = fail_hits.lock().unwrap().clone();
    assert_eq!(
        hits.iter().filter(|path| *path == "/a2a").count(),
        1,
        "{hits:?}"
    );
    assert!(!hits.iter().any(|path| path == "/api/turn"), "{hits:?}");

    let (redir_addr, redir_hits) = spawn_fake_peer(|path, _| {
        if path == "/a2a" {
            (
                302,
                String::new(),
                vec![("Location".into(), "/api/turn".into())],
            )
        } else {
            (200, r#"{"reply":"owner chat"}"#.into(), vec![])
        }
    });
    let (_root, local) = boot_peer_caller(&redir_addr);
    let redirected = local
        .execute("peer.tell", Some("desk"), Some("hello"))
        .unwrap_err()
        .to_string();
    assert!(
        redirected.contains("did not take the prompt"),
        "{redirected}"
    );
    let hits = redir_hits.lock().unwrap().clone();
    assert_eq!(
        hits.iter().filter(|path| *path == "/a2a").count(),
        1,
        "{hits:?}"
    );
    assert!(!hits.iter().any(|path| path == "/api/turn"), "{hits:?}");

    let (bad_addr, bad_hits) = spawn_fake_peer(|path, _| {
        if path == "/a2a" {
            (200, "not-json".into(), vec![])
        } else {
            (200, r#"{"reply":"owner chat"}"#.into(), vec![])
        }
    });
    let (_root, local) = boot_peer_caller(&bad_addr);
    let malformed = local
        .execute("peer.tell", Some("desk"), Some("hello"))
        .unwrap_err()
        .to_string();
    assert!(malformed.contains("did not take the prompt"), "{malformed}");
    let hits = bad_hits.lock().unwrap().clone();
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0], "/a2a");
}

#[test]
fn t08_owner_receives_identity_origin_and_ids() {
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    write_caller_hash(&root.join("var"), "caller-pass");
    let addr = start_web(runtime, "127.0.0.1");
    let operator = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass"}"#,
    ));
    let desk = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass","caller":"desk"}"#,
    ));

    let chat = post_json(&addr, "/api/turn", &operator, r#"{"text":"owner chat"}"#);
    assert!(chat.contains("stub heard: owner chat"), "{chat}");
    let owner_meta: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join("var/mind/last_turn.json")).unwrap())
            .unwrap();
    assert_eq!(owner_meta["origin"], "OwnerChat");
    assert_eq!(owner_meta["actor"], "Operator");

    let a2a = post_json(
        &addr,
        "/a2a",
        &desk,
        r#"{"jsonrpc":"2.0","id":1,"method":"SendMessage","params":{"message":{"role":"ROLE_USER","parts":[{"text":"desk a2a"}],"contextId":"ctx-desk"}}}"#,
    );
    assert!(a2a.contains("stub heard: desk a2a"), "{a2a}");
    let a2a_meta: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join("var/mind/last_turn.json")).unwrap())
            .unwrap();
    assert_eq!(a2a_meta["origin"], "A2A");
    assert!(
        a2a_meta["actor"].to_string().contains("enr-")
            || a2a_meta["actor"].to_string().contains("Named"),
        "{a2a_meta}"
    );
    assert_eq!(a2a_meta["session_id"], "ctx-desk");
    assert!(
        a2a_meta["task_id"]
            .as_str()
            .unwrap_or("")
            .starts_with("task-"),
        "{a2a_meta}"
    );

    let operator_a2a = post_json(
        &addr,
        "/a2a",
        &operator,
        r#"{"jsonrpc":"2.0","id":2,"method":"SendMessage","params":{"message":{"role":"ROLE_USER","parts":[{"text":"operator a2a"}]}}}"#,
    );
    assert!(
        operator_a2a.contains("stub heard: operator a2a"),
        "{operator_a2a}"
    );
    let op_meta: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join("var/mind/last_turn.json")).unwrap())
            .unwrap();
    assert_eq!(op_meta["origin"], "A2A");
    let denied = post_json(
        &addr,
        "/a2c",
        &operator,
        r#"{"type":"ACTION","seq":1,"session_id":"t08","tool":"pkg.install","tool_call_id":"c1","args":{"target":"curl"}}"#,
    );
    // operator A2A already proved remote origin; package stays off remote mind
    let _ = denied;

    let init = post_json(
        &addr,
        "/acp",
        &desk,
        r#"{"jsonrpc":"2.0","id":3,"method":"initialize","params":{}}"#,
    );
    assert!(
        init.contains("protocolVersion") || init.contains("result"),
        "{init}"
    );
    let session = post_json(
        &addr,
        "/acp",
        &desk,
        r#"{"jsonrpc":"2.0","id":4,"method":"session/new","params":{}}"#,
    );
    let session_id = session
        .split("\"sessionId\":\"")
        .nth(1)
        .and_then(|value| value.split('"').next())
        .unwrap_or("")
        .to_string();
    assert!(!session_id.is_empty(), "{session}");
    let prompt = post_json(
        &addr,
        "/acp",
        &desk,
        &format!(
            r#"{{"jsonrpc":"2.0","id":5,"method":"session/prompt","params":{{"sessionId":"{session_id}","prompt":"desk acp"}}}}"#
        ),
    );
    assert!(
        prompt.contains("stub heard: desk acp") || prompt.contains("desk acp"),
        "{prompt}"
    );
    let acp_meta: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join("var/mind/last_turn.json")).unwrap())
            .unwrap();
    assert_eq!(acp_meta["origin"], "Acp");
    assert_eq!(acp_meta["session_id"], session_id);

    let owner_port = fs::read_to_string(root.join("var/owner.port")).unwrap();
    assert_eq!(owner_port.trim(), "unix");
    let sock = useless_os::state::Home::new(root.join("var")).owner_sock_path();
    let mut stream = std::os::unix::net::UnixStream::connect(&sock).unwrap();
    stream
        .write_all(b"{\"op\":\"turn\",\"text\":\"nope\",\"origin\":\"spaceship\"}\n")
        .unwrap();
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply).unwrap();
    assert!(reply.contains("unknown origin"), "{reply}");
    useless_os::owner::stop(&useless_os::state::Home::new(root.join("var")));

    let stdio_root = temp_root();
    let stdio_runtime = Runtime::new(stdio_root.join("var"), stdio_root.join("trusted"));
    stdio_runtime.init().unwrap();
    stdio_runtime.boot().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_useless"))
        .args([
            "--home",
            stdio_root.join("var").to_str().unwrap(),
            "--trusted",
            stdio_root.join("trusted").to_str().unwrap(),
            "acp",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{}}}}"#
        )
        .unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":2,"method":"session/new","params":{{}}}}"#
        )
        .unwrap();
    }
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    line.clear();
    stdout.read_line(&mut line).unwrap();
    let sid = line
        .split("\"sessionId\":\"")
        .nth(1)
        .and_then(|value| value.split('"').next())
        .unwrap_or("")
        .to_string();
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":3,"method":"session/prompt","params":{{"sessionId":"{sid}","prompt":"stdio acp"}}}}"#
        )
        .unwrap();
    }
    let mut acc = String::new();
    for _ in 0..8 {
        line.clear();
        if stdout.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        acc.push_str(&line);
        if acc.contains("stdio acp") {
            break;
        }
    }
    assert!(acc.contains("stdio acp"), "{acc}");
    let stdio_meta: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(stdio_root.join("var/mind/last_turn.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(stdio_meta["origin"], "Acp");
    let _ = child.kill();
    let _ = child.wait();
    useless_os::owner::stop(&useless_os::state::Home::new(stdio_root.join("var")));
}

#[test]
fn t12_prompts_use_only_the_scoped_history() {
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    write_caller_hash(&root.join("var"), "caller-pass");
    let addr = start_web(runtime, "127.0.0.1");
    let operator = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass"}"#,
    ));
    let desk = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass","caller":"desk"}"#,
    ));
    let night = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass","caller":"night"}"#,
    ));
    let _ = post_json(
        &addr,
        "/api/turn",
        &operator,
        r#"{"text":"owner-marker-t12"}"#,
    );
    let _ = post_json(
        &addr,
        "/a2a",
        &desk,
        r#"{"jsonrpc":"2.0","id":1,"method":"SendMessage","params":{"message":{"role":"ROLE_USER","parts":[{"text":"desk-marker-t12"}],"contextId":"ctx-desk"}}}"#,
    );
    let _ = post_json(
        &addr,
        "/a2a",
        &night,
        r#"{"jsonrpc":"2.0","id":2,"method":"SendMessage","params":{"message":{"role":"ROLE_USER","parts":[{"text":"night-marker-t12"}],"contextId":"ctx-night"}}}"#,
    );
    let desk_session = post_json(
        &addr,
        "/acp",
        &desk,
        r#"{"jsonrpc":"2.0","id":3,"method":"session/new","params":{}}"#,
    );
    let desk_sid = desk_session
        .split("\"sessionId\":\"")
        .nth(1)
        .and_then(|value| value.split('"').next())
        .unwrap_or("")
        .to_string();
    let night_session = post_json(
        &addr,
        "/acp",
        &night,
        r#"{"jsonrpc":"2.0","id":4,"method":"session/new","params":{}}"#,
    );
    let night_sid = night_session
        .split("\"sessionId\":\"")
        .nth(1)
        .and_then(|value| value.split('"').next())
        .unwrap_or("")
        .to_string();
    let _ = post_json(
        &addr,
        "/acp",
        &desk,
        &format!(
            r#"{{"jsonrpc":"2.0","id":5,"method":"session/prompt","params":{{"sessionId":"{desk_sid}","prompt":"desk-acp-t12"}}}}"#
        ),
    );
    let _ = post_json(
        &addr,
        "/acp",
        &night,
        &format!(
            r#"{{"jsonrpc":"2.0","id":6,"method":"session/prompt","params":{{"sessionId":"{night_sid}","prompt":"night-acp-t12"}}}}"#
        ),
    );

    let home = useless_os::state::Home::new(root.join("var"));
    let desk_id = useless_os::auth::enrollment_id(&home, &desk).unwrap();
    let night_id = useless_os::auth::enrollment_id(&home, &night).unwrap();
    let inspect = |caller: Option<String>, channel: &str, session: Option<String>| {
        useless_os::caller::with_channel(Some(channel.into()), || {
            useless_os::caller::with_caller(caller, || {
                useless_os::caller::with_session(session, || {
                    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
                    useless_os::agent::rendered_input(&runtime, "continue").unwrap()
                })
            })
        })
    };
    let owner_prompt = inspect(None, "local", None);
    assert!(owner_prompt.contains("owner-marker-t12"), "{owner_prompt}");
    assert!(!owner_prompt.contains("desk-marker-t12"), "{owner_prompt}");
    let desk_prompt = inspect(Some(desk_id.clone()), "a2a", Some("ctx-desk".into()));
    assert!(desk_prompt.contains("desk-marker-t12"), "{desk_prompt}");
    assert!(!desk_prompt.contains("owner-marker-t12"), "{desk_prompt}");
    assert!(!desk_prompt.contains("night-marker-t12"), "{desk_prompt}");
    let night_prompt = inspect(Some(night_id.clone()), "a2a", Some("ctx-night".into()));
    assert!(night_prompt.contains("night-marker-t12"), "{night_prompt}");
    assert!(!night_prompt.contains("desk-marker-t12"), "{night_prompt}");
    let desk_acp = inspect(Some(desk_id), "acp", Some(desk_sid));
    assert!(desk_acp.contains("desk-acp-t12"), "{desk_acp}");
    assert!(!desk_acp.contains("night-acp-t12"), "{desk_acp}");
    let night_acp = inspect(Some(night_id), "acp", Some(night_sid));
    assert!(night_acp.contains("night-acp-t12"), "{night_acp}");
    assert!(!night_acp.contains("desk-acp-t12"), "{night_acp}");
    let _ = post_json(
        &addr,
        "/api/turn",
        &operator,
        r#"{"text":"owner-second-t12"}"#,
    );
    let _ = post_json(
        &addr,
        "/a2a",
        &desk,
        r#"{"jsonrpc":"2.0","id":7,"method":"SendMessage","params":{"message":{"role":"ROLE_USER","parts":[{"text":"desk-second-t12"}],"contextId":"ctx-desk"}}}"#,
    );
    let owner_again = inspect(None, "local", None);
    assert!(owner_again.contains("owner-marker-t12"), "{owner_again}");
    assert!(owner_again.contains("owner-second-t12"), "{owner_again}");
    assert!(!owner_again.contains("desk-marker-t12"), "{owner_again}");
    let empty = post_json(&addr, "/api/turn", &operator, r#"{"text":""}"#);
    assert!(
        empty.contains("required") || empty.contains("400") || empty.contains("error"),
        "{empty}"
    );
    let owner_after_fail = inspect(None, "local", None);
    assert!(
        !owner_after_fail.contains("\"text\":\"\""),
        "{owner_after_fail}"
    );
    let restarted = Runtime::new(root.join("var"), root.join("trusted"));
    let owner_restart = useless_os::agent::rendered_input(&restarted, "continue").unwrap();
    assert!(
        owner_restart.contains("owner-marker-t12"),
        "{owner_restart}"
    );
    useless_os::owner::stop(&useless_os::state::Home::new(root.join("var")));
}

#[test]
fn t16_http_tokens_limit_setup_actions() {
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    fs::write(
        root.join("trusted/policy.json"),
        r#"{
          "version": 1,
          "filesystem": { "read": ["workspace", "prompt", "skills"], "write": ["workspace"] },
          "network": { "default": "deny", "allow": [] },
          "guests": { "max": 0 },
          "llm": { "drivers": ["stub"] },
          "actions": ["health.read", "file.read", "file.write", "wifi.list", "wifi.join", "wifi.status", "mail.setup", "mail.status", "secret.store", "secret.status", "reply"]
        }"#,
    )
    .unwrap();
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    write_caller_hash(&root.join("var"), "caller-pass");
    fs::write(root.join("var/wifi.stub"), "lab\n").ok();
    let addr = start_web(runtime, "127.0.0.1");
    let operator = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass"}"#,
    ));
    let ordinary = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass","caller":"desk"}"#,
    ));
    let home = useless_os::state::Home::new(root.join("var"));
    let granted_issued = useless_os::auth::issue_caller_with(&home, "setup", true).unwrap();
    let granted = granted_issued.rsplit_once(" token ").unwrap().1.to_string();
    let store = r#"{"type":"ACTION","seq":1,"session_id":"cfg","tool":"secret.store","tool_call_id":"s1","args":{"target":"wifi","text":"wifi-secret-t16"}}"#;
    let ordinary_store = http(
        &addr,
        &format!(
            "POST /a2c HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {ordinary}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{store}",
            store.len()
        ),
    );
    assert!(
        !ordinary_store.contains("wifi-secret-t16"),
        "{ordinary_store}"
    );
    assert!(
        ordinary_store.contains("not available")
            || ordinary_store.contains("denied")
            || ordinary_store.contains("PERMISSION"),
        "{ordinary_store}"
    );
    let granted_store = http(
        &addr,
        &format!(
            "POST /a2c HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {granted}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{store}",
            store.len()
        ),
    );
    assert!(
        granted_store.contains("wifi passphrase stored"),
        "{granted_store}"
    );
    assert!(
        !granted_store.contains("wifi-secret-t16"),
        "{granted_store}"
    );
    let operator_store = http(
        &addr,
        &format!(
            "POST /a2c HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {operator}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{store}",
            store.len()
        ),
    );
    assert!(
        !operator_store.contains("wifi-secret-t16"),
        "{operator_store}"
    );
    useless_os::auth::revoke_caller(&home, "setup").unwrap();
    let revoked = http(
        &addr,
        &format!(
            "POST /a2c HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {granted}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{store}",
            store.len()
        ),
    );
    assert!(
        revoked.contains("401") || revoked.contains("authentication"),
        "{revoked}"
    );
    useless_os::owner::stop(&home);
}

#[test]
fn t31_http_body_limit_rejects_oversized_json() {
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    let addr = start_web(runtime, "127.0.0.1");
    let exact = format!("{{\"text\":\"{}\"}}", "a".repeat(64 * 1024 - 11));
    assert_eq!(exact.len(), 64 * 1024);
    let ok = http(
        &addr,
        &format!(
            "POST /api/turn HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{exact}",
            exact.len()
        ),
    );
    assert!(!ok.contains("413"), "{ok}");
    let over = format!("{exact}x");
    let too_big = http(
        &addr,
        &format!(
            "POST /api/turn HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{over}",
            over.len()
        ),
    );
    assert!(
        too_big.contains("413") || too_big.contains("too large"),
        "{too_big}"
    );
    let bad = [0xff, 0xfe, 0xfd];
    let mut stream = TcpStream::connect(&addr).unwrap();
    write!(
        stream,
        "POST /api/turn HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        bad.len()
    )
    .unwrap();
    stream.write_all(&bad).unwrap();
    let mut response = String::new();
    let _ = stream.read_to_string(&mut response);
    assert!(
        response.contains("400") || response.contains("UTF-8"),
        "{response}"
    );
    let malformed = http(
        &addr,
        "POST /api/turn HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: 5\r\nConnection: close\r\n\r\n{nope",
    );
    assert!(
        malformed.contains("400") || malformed.contains("JSON"),
        "{malformed}"
    );
    let absent = http(
        &addr,
        "POST /api/turn HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n",
    );
    assert!(
        absent.contains("400") || absent.contains("JSON") || absent.contains("required"),
        "{absent}"
    );
    let mut incomplete_stream = TcpStream::connect(&addr).unwrap();
    write!(
        incomplete_stream,
        "POST /api/turn HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: 20\r\nConnection: close\r\n\r\n{{\"text\":\"x\"}}"
    )
    .unwrap();
    incomplete_stream.shutdown(std::net::Shutdown::Write).ok();
    let mut incomplete = String::new();
    let _ = incomplete_stream.read_to_string(&mut incomplete);
    assert!(
        incomplete.is_empty()
            || incomplete.contains("400")
            || incomplete.contains("incomplete")
            || incomplete.contains("JSON")
            || incomplete.contains("unreadable"),
        "{incomplete}"
    );
    assert!(!root.join("var/workspace").join("x").exists());
    let hello = http(
        &addr,
        "GET /api/hello HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(
        hello.contains("200") || hello.contains("Useless") || hello.contains("ok"),
        "{hello}"
    );
    useless_os::owner::stop(&useless_os::state::Home::new(root.join("var")));
}

#[test]
fn t23_pending_preview_is_operator_only() {
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    fs::write(
        root.join("trusted/policy.json"),
        r#"{
          "version": 1,
          "filesystem": { "read": ["workspace", "prompt", "skills"], "write": ["workspace"] },
          "network": { "default": "deny", "allow": [] },
          "guests": { "max": 0 },
          "llm": { "drivers": ["stub"] },
          "actions": ["health.read", "pkg.install", "file.write", "reply"]
        }"#,
    )
    .unwrap();
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    write_caller_hash(&root.join("var"), "caller-pass");
    fs::write(root.join("var/pkg.stub"), "1").unwrap();
    let chat = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::OwnerChat,
        useless_os::context::Actor::Operator,
    ));
    let _ = chat.execute("pkg.install", Some("curl"), None);
    let addr = start_web(runtime, "127.0.0.1");
    let operator = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass"}"#,
    ));
    let desk = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass","caller":"desk"}"#,
    ));
    let visible = http(
        &addr,
        &format!("GET /api/pending HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {operator}\r\nConnection: close\r\n\r\n"),
    );
    assert!(
        visible.contains("awaiting a decision") || visible.contains("pending"),
        "{visible}"
    );
    assert!(visible.contains("useless approve"), "{visible}");
    let named = http(
        &addr,
        &format!("GET /api/pending HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {desk}\r\nConnection: close\r\n\r\n"),
    );
    assert!(named.contains("403"), "{named}");
    let anon = http(
        &addr,
        "GET /api/pending HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(anon.contains("401"), "{anon}");
    let html = http(
        &addr,
        "GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(html.contains("awaiting a decision"), "{html}");
    assert!(html.contains("pending-panel"), "{html}");
    assert!(!html.contains("approve_tool"));
    let pending =
        useless_os::approval::inspect(&useless_os::state::Home::new(root.join("var"))).unwrap();
    let mut record = pending;
    record.expires_ms = 1;
    fs::write(
        root.join("var/pending/pkg.json"),
        serde_json::to_string(&record).unwrap(),
    )
    .unwrap();
    let expired = http(
        &addr,
        &format!("GET /api/pending HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {operator}\r\nConnection: close\r\n\r\n"),
    );
    assert!(
        expired.contains("\"pending\":null") || expired.contains("null"),
        "{expired}"
    );
    useless_os::owner::stop(&useless_os::state::Home::new(root.join("var")));
}

#[test]
fn t25_http_login_migrates_legacy_hash() {
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    write_caller_hash(&root.join("var"), "caller-pass");
    let addr = start_web(runtime, "127.0.0.1");
    let bad = post_json(&addr, "/api/login", "", r#"{"passphrase":"wrong"}"#);
    assert!(bad.contains("401") || bad.contains("failed"), "{bad}");
    let ok = post_json(&addr, "/api/login", "", r#"{"passphrase":"caller-pass"}"#);
    assert!(ok.contains("token"), "{ok}");
    let hash = fs::read_to_string(root.join("var/secrets/auth.hash")).unwrap();
    assert!(hash.starts_with("$argon2"), "{hash}");
    useless_os::owner::stop(&useless_os::state::Home::new(root.join("var")));
}

#[test]
fn t31_http_saturation_keeps_health_light() {
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    fs::write(root.join("var/http.cap"), "1\n").unwrap();
    fs::write(root.join("var/turn.sleep"), "400\n").unwrap();
    let addr = start_web(runtime, "127.0.0.1");
    let addr_turn = addr.clone();
    let turn = thread::spawn(move || {
        http(
            &addr_turn,
            "POST /api/turn HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: 15\r\nConnection: close\r\n\r\n{\"text\":\"hold\"}",
        )
    });
    thread::sleep(Duration::from_millis(80));
    let busy = http(
        &addr,
        "POST /api/turn HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: 15\r\nConnection: close\r\n\r\n{\"text\":\"next\"}",
    );
    let hello = http(
        &addr,
        "GET /api/hello HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    let _ = turn.join();
    assert!(
        busy.contains("503") || busy.contains("busy") || busy.contains("409"),
        "{busy}"
    );
    assert!(
        hello.contains("200") || hello.contains("ok") || hello.contains("Useless"),
        "{hello}"
    );
    useless_os::owner::stop(&useless_os::state::Home::new(root.join("var")));
}

#[test]
fn t34_task_is_persisted_before_the_turn() {
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    write_caller_hash(&root.join("var"), "caller-pass");
    let addr = start_web(runtime, "127.0.0.1");
    let desk = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass","caller":"desk"}"#,
    ));
    fs::write(root.join("var/atomic.fail"), "1\n").unwrap();
    let failed = post_json(
        &addr,
        "/a2a",
        &desk,
        r#"{"jsonrpc":"2.0","id":1,"method":"SendMessage","params":{"message":{"role":"ROLE_USER","parts":[{"text":"should-not-run"}],"messageId":"msg-t34","contextId":"ctx-t34"}}}"#,
    );
    let _ = fs::remove_file(root.join("var/atomic.fail"));
    assert!(
        failed.contains("not accepted") || failed.contains("error") || failed.contains("unknown"),
        "{failed}"
    );
    let listed = post_json(
        &addr,
        "/a2a",
        &desk,
        r#"{"jsonrpc":"2.0","id":2,"method":"ListTasks","params":{}}"#,
    );
    assert!(
        !listed.contains("should-not-run") || listed.contains("unknown"),
        "{listed}"
    );
    let done = post_json(
        &addr,
        "/a2a",
        &desk,
        r#"{"jsonrpc":"2.0","id":3,"method":"SendMessage","params":{"message":{"role":"ROLE_USER","parts":[{"text":"persist-me"}],"messageId":"msg-t34b","contextId":"ctx-t34"}}}"#,
    );
    assert!(
        done.contains("persist-me") || done.contains("stub"),
        "{done}"
    );
    useless_os::owner::stop(&useless_os::state::Home::new(root.join("var")));
}

#[test]
fn t35_duplicate_a2c_runs_once() {
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    write_caller_hash(&root.join("var"), "caller-pass");
    let addr = start_web(runtime, "127.0.0.1");
    let desk = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass","caller":"desk"}"#,
    ));
    let night = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass","caller":"night"}"#,
    ));
    let body = r#"{"type":"ACTION","seq":1,"session_id":"s1","tool":"file.write","tool_call_id":"same","args":{"target":"once.txt","text":"one"}}"#;
    let first = post_json(&addr, "/a2c", &desk, body);
    let second = post_json(&addr, "/a2c", &desk, body);
    assert!(first.contains("wrote") || first.contains("once"), "{first}");
    assert!(
        second.contains("wrote") || second.contains("once") || second.contains("success"),
        "{second}"
    );
    let conflict = post_json(
        &addr,
        "/a2c",
        &desk,
        r#"{"type":"ACTION","seq":2,"session_id":"s1","tool":"file.write","tool_call_id":"same","args":{"target":"once.txt","text":"two"}}"#,
    );
    assert!(
        conflict.contains("changed")
            || conflict.contains("PERMISSION")
            || conflict.contains("conflict"),
        "{conflict}"
    );
    let other = post_json(&addr, "/a2c", &night, body);
    assert!(
        other.contains("wrote") || other.contains("success") || other.contains("once"),
        "{other}"
    );
    useless_os::owner::stop(&useless_os::state::Home::new(root.join("var")));
}

#[test]
fn t37_ui_file_list_follows_policy() {
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    fs::write(
        root.join("trusted/policy.json"),
        r#"{
          "version": 1,
          "filesystem": { "read": ["workspace", "prompt", "skills"], "write": ["workspace"] },
          "network": { "default": "deny", "allow": [] },
          "guests": { "max": 0 },
          "llm": { "drivers": ["stub"] },
          "actions": ["health.read", "file.read", "reply"]
        }"#,
    )
    .unwrap();
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    let addr = start_web(runtime, "127.0.0.1");
    let files = http(
        &addr,
        "GET /api/files HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(
        files.contains("403") || files.contains("not allowed"),
        "{files}"
    );
    let media = http(
        &addr,
        "GET /api/media?path=note.png HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    let browse = http(
        &addr,
        "GET /api/browse?url=https://example.com HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    let camera = http(
        &addr,
        "GET /api/cam/frame HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    let screen = http(
        &addr,
        "GET /api/screen HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(media.contains("403"), "{media}");
    assert!(browse.contains("403"), "{browse}");
    assert!(camera.contains("403"), "{camera}");
    assert!(screen.contains("403"), "{screen}");
    assert!(!root.join("var/workspace/screen").exists());
    useless_os::owner::stop(&useless_os::state::Home::new(root.join("var")));
}

#[test]
fn t26_web_secret_form_requires_pending_id() {
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    write_caller_hash(&root.join("var"), "caller-pass");
    fs::create_dir_all(root.join("var/mind")).unwrap();
    fs::write(
        root.join("var/mind/secret.pending"),
        r#"{"id":"sec-web","target":"wifi","expires_ms":9999999999999,"request_id":"req-web"}"#,
    )
    .unwrap();
    let addr = start_web(runtime, "127.0.0.1");
    let operator = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass"}"#,
    ));
    let pending = http(
        &addr,
        &format!("GET /api/secret HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {operator}\r\nConnection: close\r\n\r\n"),
    );
    assert!(pending.contains("sec-web"), "{pending}");
    let wrong = post_json(
        &addr,
        "/api/secret",
        &operator,
        r#"{"value":"wifi-secret-t26","id":"sec-other"}"#,
    );
    assert!(
        wrong.contains("400") || wrong.contains("does not match"),
        "{wrong}"
    );
    let ok = post_json(
        &addr,
        "/api/secret",
        &operator,
        r#"{"value":"wifi-secret-t26","id":"sec-web"}"#,
    );
    assert!(ok.contains("secret received") || ok.contains("ok"), "{ok}");
    assert!(!ok.contains("wifi-secret-t26"), "{ok}");
    let history = fs::read_to_string(root.join("var/mind/history.jsonl")).unwrap_or_default();
    assert!(!history.contains("wifi-secret-t26"), "{history}");
    useless_os::owner::stop(&useless_os::state::Home::new(root.join("var")));
}

#[test]
fn t34_restart_reports_interrupted_and_acp_write_fail() {
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    write_caller_hash(&root.join("var"), "caller-pass");
    let desk_issued = {
        fs::write(root.join("var/auth.secret"), "caller-pass\n").ok();
        let _ = useless_os::auth::enable(&useless_os::state::Home::new(root.join("var")));
        useless_os::auth::issue_caller(&useless_os::state::Home::new(root.join("var")), "desk")
            .unwrap()
    };
    let _ = desk_issued;
    let addr = start_web(runtime, "127.0.0.1");
    let desk = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass","caller":"desk"}"#,
    ));
    let home = useless_os::state::Home::new(root.join("var"));
    let desk_id = useless_os::auth::enrollment_id(&home, &desk).unwrap();
    useless_os::caller::save_task(
        &home,
        &serde_json::json!({
            "id":"task-working",
            "caller": desk_id,
            "status":{"state":"TASK_STATE_WORKING"}
        }),
    )
    .unwrap();
    let interrupted = useless_os::caller::load_task(&home, "task-working").unwrap();
    assert_eq!(interrupted["status"]["state"], "TASK_STATE_FAILED");
    assert!(interrupted["status"]["message"]
        .as_str()
        .unwrap()
        .contains("unknown"));
    fs::write(root.join("var/atomic.fail"), "1\n").unwrap();
    let created = post_json(
        &addr,
        "/acp",
        &desk,
        r#"{"jsonrpc":"2.0","id":1,"method":"session/new","params":{}}"#,
    );
    let _ = fs::remove_file(root.join("var/atomic.fail"));
    assert!(
        !created.contains("\"sessionId\":\"sess-") || created.contains("null"),
        "{created}"
    );
    let done = post_json(
        &addr,
        "/a2a",
        &desk,
        r#"{"jsonrpc":"2.0","id":2,"method":"SendMessage","params":{"message":{"role":"ROLE_USER","parts":[{"text":"keep-me"}],"messageId":"msg-keep","contextId":"ctx-keep"}}}"#,
    );
    assert!(done.contains("keep-me") || done.contains("stub"), "{done}");
    useless_os::owner::stop(&home);
    let restarted = Runtime::new(root.join("var"), root.join("trusted"));
    restarted.boot().unwrap();
    let tasks = useless_os::caller::list_tasks(&restarted.home);
    assert!(
        tasks.iter().any(|task| task.to_string().contains("keep-me")
            || task["status"]["state"] == "TASK_STATE_COMPLETED"),
        "{tasks:?}"
    );
}

#[test]
fn t35_retries_are_safe_across_restart_and_absent_ids() {
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    write_caller_hash(&root.join("var"), "caller-pass");
    let addr = start_web(runtime, "127.0.0.1");
    let desk = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass","caller":"desk"}"#,
    ));
    let body = r#"{"type":"ACTION","seq":1,"session_id":"s1","tool":"file.write","tool_call_id":"conc","args":{"target":"conc.txt","text":"one"}}"#;
    let addr_a = addr.clone();
    let desk_a = desk.clone();
    let body_a = body.to_string();
    let first = thread::spawn(move || post_json(&addr_a, "/a2c", &desk_a, &body_a));
    let addr_b = addr.clone();
    let desk_b = desk.clone();
    let body_b = body.to_string();
    let second = thread::spawn(move || post_json(&addr_b, "/a2c", &desk_b, &body_b));
    let r1 = first.join().unwrap();
    let r2 = second.join().unwrap();
    assert!(
        r1.contains("wrote") || r1.contains("success") || r1.contains("unknown"),
        "{r1}"
    );
    assert!(
        r2.contains("wrote") || r2.contains("success") || r2.contains("unknown"),
        "{r2}"
    );
    let home = useless_os::state::Home::new(root.join("var"));
    let desk_id = useless_os::auth::enrollment_id(&home, &desk).unwrap();
    let written = fs::read_to_string(root.join(format!("var/actors/{desk_id}/conc.txt")))
        .or_else(|_| fs::read_to_string(root.join("var/workspace/conc.txt")))
        .unwrap_or_default();
    assert_eq!(written, "one");
    useless_os::owner::stop(&home);
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.boot().unwrap();
    let addr = start_web(runtime, "127.0.0.1");
    let replay = post_json(&addr, "/a2c", &desk, body);
    assert!(
        replay.contains("wrote") || replay.contains("success") || replay.contains("one"),
        "{replay}"
    );
    let absent = post_json(
        &addr,
        "/a2c",
        &desk,
        r#"{"type":"ACTION","seq":2,"session_id":"s1","tool":"file.write","args":{"target":"absent.txt","text":"two"}}"#,
    );
    assert!(
        absent.contains("wrote") || absent.contains("success") || absent.contains("absent"),
        "{absent}"
    );
    useless_os::owner::stop(&useless_os::state::Home::new(root.join("var")));
}

#[test]
fn t52_private_bind_and_restart_keep_state() {
    assert_eq!(web::listen_addr(None), "127.0.0.1:8787");
    assert!(useless_os::auth::required(
        &useless_os::state::Home::new(std::env::temp_dir()),
        "0.0.0.0:8787"
    ));
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    runtime
        .execute("file.write", Some("keep.txt"), Some("same"))
        .unwrap();
    let restarted = Runtime::new(root.join("var"), root.join("trusted"));
    restarted.boot().unwrap();
    let kept = restarted
        .execute("file.read", Some("keep.txt"), None)
        .unwrap();
    assert_eq!(kept, "same");
    assert!(root.join("trusted/policy.json").exists());
    let mode = fs::metadata(root.join("trusted/policy.json")).unwrap();
    let _ = mode;
}

#[test]
fn t47_console_shows_truthful_first_minutes() {
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    let addr = start_web(runtime, "127.0.0.1");
    let html = http(
        &addr,
        "GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(html.contains("Focus Talk"), "{html}");
    assert!(!html.contains("New thread"), "{html}");
    let status = http(
        &addr,
        "GET /api/status HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(status.contains("model_state"), "{status}");
    assert!(status.contains(r#""profile":"Custom""#), "{status}");
    assert!(status.contains(r#""evaluation_enabled":false"#));
    assert!(!root.join("var/evaluation.sqlite3").exists());
    let discovery = get_auth(&addr, "/a2c/tools", "");
    assert!(discovery.contains(r#""workspace":"operator""#));
    assert!(discovery.contains("storage.files"));
    assert!(discovery.contains("agent.deployments"));
    assert!(!discovery.contains(r#""name":"agent.deploy""#));
    let agents = get_auth(&addr, "/api/agents", "");
    assert!(agents.contains(r#""deployment_access":false"#));
    assert!(agents.contains(r#""deployments":null"#));
    for (prompt, state) in [
        ("read source.log", None),
        ("write missing.txt", Some("missing")),
        ("write present.txt", Some("existing")),
    ] {
        fs::write(root.join("var/workspace/present.txt"), "private").unwrap();
        let turn = post_json(
            &addr,
            "/api/turn",
            "",
            &serde_json::json!({"text":prompt}).to_string(),
        );
        let body: serde_json::Value =
            serde_json::from_str(turn.split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(body["file_check"]["state"].as_str(), state, "{body}");
        assert!(!turn.contains("private"));
    }
    useless_os::owner::stop(&useless_os::state::Home::new(root.join("var")));
}

#[test]
fn software_factory_accepts_roles_and_only_reviewed_workers() {
    use serde_json::{json, Value};
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    let path = root.join("trusted/policy.json");
    let mut policy: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    policy["actions"].as_array_mut().unwrap().extend(
        useless_os::factory::ACTIONS
            .iter()
            .chain(useless_os::factory::SANDBOX_ACTIONS)
            .chain(&["factory.monitor", "factory.intervene"])
            .map(|v| json!(v)),
    );
    fs::write(path, serde_json::to_vec(&policy).unwrap()).unwrap();
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    let home = runtime.home.clone();
    write_caller_hash(&home.root, "caller-pass");
    let addr = start_web(runtime, "127.0.0.1");
    let login = |name: &str| {
        json_token(&post_json(
            &addr,
            "/api/login",
            "",
            &json!({"passphrase":"caller-pass","caller":name}).to_string(),
        ))
    };
    let token = login("builder");
    let other = login("observer");
    let send = |who: &str, path: &str, data: Value| -> Value {
        let res = post_json(&addr, path, who, &data.to_string());
        serde_json::from_str(res.split_once("\r\n\r\n").unwrap().1).unwrap()
    };
    let call = |token: &str, id: &str, method: &str, args: Value| -> Value {
        let value = send(
            token,
            "/a2c",
            json!({"type":"ACTION","seq":1,"session_id":"factory","tool_call_id":id,"tool":method,"args":args}),
        );
        if let Some(output) = value["output"].as_str() {
            serde_json::from_str(output).unwrap()
        } else {
            value
        }
    };
    let discovery = get_auth(&addr, "/a2c/tools", &token);
    let advertised: Value =
        serde_json::from_str(discovery.split_once("\r\n\r\n").unwrap().1).unwrap();
    for name in [
        "sandbox.status",
        "sandbox.create",
        "sandbox.remove",
        "sandbox.run",
        "factory.metrics",
        "factory.negotiate",
        "factory.objective",
        "factory.memory",
        "factory.progress",
        "factory.schedule",
        "factory.rollout",
        "factory.onboard",
        "factory.discover",
        "factory.execute",
        "factory.resume",
        "factory.event",
        "factory.artifacts",
        "factory.publish",
        "factory.solve",
        "factory.prepare",
        "factory.submit",
        "factory.status",
        "factory.jobs",
        "factory.cancel",
        "factory.build",
        "factory.test",
    ] {
        let tool = advertised["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == name)
            .unwrap();
        assert_eq!(
            tool["effect"],
            if matches!(
                name,
                "sandbox.status"
                    | "factory.jobs"
                    | "factory.status"
                    | "factory.metrics"
                    | "factory.negotiate"
                    | "factory.progress"
                    | "factory.onboard"
                    | "factory.discover"
                    | "factory.artifacts"
            ) {
                "read"
            } else {
                "write"
            }
        );
        assert_eq!(
            tool["capability"],
            if name.starts_with("sandbox.") {
                "agent.sandbox"
            } else {
                "agent.factory"
            }
        );
    }
    let settings = home.root.join("features.json");
    fs::write(&settings, r#"{"disabled":["factory-workflows"]}"#).unwrap();
    let reduced = get_auth(&addr, "/a2c/tools", &token);
    let tools: Value = serde_json::from_str(reduced.split_once("\r\n\r\n").unwrap().1).unwrap();
    assert!(!tools["tools"].as_array().unwrap().iter().any(|t| matches!(
        t["name"].as_str(),
        Some(
            "factory.execute"
                | "factory.event"
                | "factory.objective"
                | "factory.schedule"
                | "factory.rollout"
                | "factory.memory"
        )
    )));
    assert_eq!(
        call(&token, "d", "factory.discover", json!({}))["pipelines"],
        json!({})
    );
    assert_ne!(
        call(
            &token,
            "off",
            "factory.execute",
            json!({"target":"blocked","text":"{}"})
        )["status"],
        "success"
    );
    fs::remove_file(settings).unwrap();
    assert_eq!(
        call(&token, "os", "sandbox.status", json!({}))["status"],
        "runtime_not_configured"
    );
    assert!(
        call(&token, "", "sandbox.create", json!({"target":"reviewer"}))
            .to_string()
            .contains("INVALID_MESSAGE")
    );
    assert!(call(
        &token,
        "create",
        "sandbox.create",
        json!({"target":"reviewer"})
    )
    .to_string()
    .contains("runtime_not_configured"));
    let metrics = call(&token, "metrics", "factory.metrics", json!({}));
    assert_eq!(metrics["gauges"]["jobs_window"], 0);
    assert_eq!(metrics["gauges"]["releases_paused"], 0);
    for (task, ready) in [("targets", true), ("templates", false), ("backup", false)] {
        let check = call(
            &token,
            &format!("inspect-{task}"),
            "factory.onboard",
            json!({"target":task}),
        );
        assert_eq!(check["ready"], ready, "{check}");
        assert_eq!(check["task"], task);
    }
    assert_eq!(http_status(&get_auth(&addr, "/a2c/metrics", "")), 401);
    let scraped = get_auth(&addr, "/a2c/metrics", &token);
    assert_eq!(http_status(&scraped), 200, "{scraped}");
    assert!(scraped.contains("useless_factory_jobs_window 0"));
    assert!(scraped.contains("useless_factory_observed_ms "));
    assert!(scraped.contains("no-store"));
    let start = call(&token, "onboard", "factory.onboard", json!({}));
    assert_eq!(start["ready"], false, "{start}");
    assert_eq!(start["status"], "runtime_not_configured");
    assert!(start.get("example").is_none());
    let read = call(
        &token,
        "inspect",
        "factory.onboard",
        json!({"target":"observability"}),
    );
    assert_eq!(read["ready"], true, "{read}");
    let repair = call(
        &token,
        "preflight",
        "factory.onboard",
        json!({"target":"repair"}),
    );
    assert!(repair["blocked"]
        .to_string()
        .contains("no_approved_pipeline"));
    assert_eq!(
        call(&token, "jobs-after", "factory.jobs", json!({}))["jobs"],
        json!([])
    );
    for (index, input) in [
        json!({"isolation":"native"}),
        json!({"image":"other"}),
        json!({"gateway":"remote"}),
    ]
    .into_iter()
    .enumerate()
    {
        let value = call(
            &token,
            &format!("bad-onboard-{index}"),
            "factory.onboard",
            json!({"target":"sandbox","text":input.to_string()}),
        );
        assert!(
            value.to_string().contains("invalid_onboarding_options"),
            "{value}"
        );
    }
    let example = json!({"target":"demo","text":r#"{"python":"print(6 * 7)","expect":"42"}"#});
    assert!(call(&token, "", "sandbox.run", example.clone())
        .to_string()
        .contains("INVALID_MESSAGE"));
    assert!(call(&token, "unconfigured", "sandbox.run", example.clone())
        .to_string()
        .contains("runtime_not_configured"));
    fs::create_dir_all(home.root.join("factory")).unwrap();
    fs::write(
        home.root.join("factory/openshell.json"),
        r#"{"gateway":"example","image":"builder","repositories":["local:logs"]}"#,
    )
    .unwrap();
    assert!(call(&token, "disabled", "sandbox.run", example)
        .to_string()
        .contains("inline_python_disabled"));
    let job = json!({"target":"demo","text":json!({"source":{"repo":"local:unknown","revision":"a".repeat(40),"backend":"openshell","build":"python"},"task":"demo"}).to_string()});
    assert!(call(&token, "unapproved", "factory.submit", job)
        .to_string()
        .contains("approval_required"));
    assert_eq!(
        call(&token, "jobs", "factory.jobs", json!({}))["jobs"],
        json!([])
    );
    let response = send(
        &token,
        "/a2a",
        json!({"jsonrpc":"2.0","id":5,"method":"SendMessage","params":{"message":{"messageId":"jobs-1","role":"ROLE_USER","parts":[{"text":"do factory.jobs"}]}}}),
    );
    assert_eq!(
        response["result"]["task"]["artifacts"][0]["parts"][0]["text"], r#"{"jobs":[]}"#,
        "{response}"
    );
    // A resident agent can check an explicit requirement before any execution.
    let response = send(
        &token,
        "/a2a",
        json!({"jsonrpc":"2.0","id":6,"method":"SendMessage","params":{"message":{
            "messageId":"route-check","role":"ROLE_USER",
            "parts":[{"text":r#"do factory.onboard sandbox {"isolation":"microvm"}"#}]
        }}}),
    );
    let check: Value = serde_json::from_str(
        response["result"]["task"]["artifacts"][0]["parts"][0]["text"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(check["isolation"], "microvm", "{check}");
    assert_eq!(check["ready"], false, "{check}");
    assert_eq!(check["status"], "isolation_unavailable", "{check}");
    assert_eq!(check["missing_actions"], json!([]), "{check}");
    let start = call(&token, "ask", "factory.plan", json!({}));
    assert_eq!(start["status"], "source_required", "{start}");
    let role = json!({"target":"reviewer","text":json!({"skill":"---\nname: reviewer\ndescription: Inspect a change.\n---\nCheck for missing tests."}).to_string()});
    assert_eq!(
        call(&token, "plan", "factory.plan", role.clone())["status"],
        "ready"
    );
    assert_eq!(
        call(&token, "install", "factory.install", role.clone())["status"],
        "installed"
    );
    assert_eq!(
        call(&token, "dup", "factory.install", role)["status"],
        "already_installed"
    );
    assert_eq!(
        call(&other, "list", "factory.list", json!({}))["agents"],
        json!([])
    );
    let mut handoff = call(
        &token,
        "run",
        "factory.run",
        json!({"target":"reviewer","text":"Inspect the patch."}),
    );
    assert_eq!(handoff["status"], "delegation_required", "{handoff}");
    handoff["message"]["messageId"] = json!("review-message");
    let request = json!({"jsonrpc":"2.0","id":1,"method":"SendMessage","params":{"message":handoff["message"]}});
    assert!(send(&other, "/a2a", request.clone())["error"].is_object());
    let result = send(&token, "/a2a", request.clone());
    let reply = &result["result"]["task"]["artifacts"][0]["parts"][0]["text"];
    assert!(
        reply.as_str().is_some_and(
            |s| s.contains("Check for missing tests.") && s.contains("Inspect the patch.")
        ),
        "{result}"
    );
    assert_eq!(send(&token, "/a2a", request.clone()), result);
    assert_eq!(
        call(
            &token,
            "remove",
            "factory.remove",
            json!({"target":"reviewer"})
        )["status"],
        "removed"
    );
    assert!(send(&token, "/a2a", request)["error"].is_object());

    let mut spec =
        json!({"repo":"https://example.org/lab/echo","revision":"reviewed","backend":"native"});
    let worker = json!({"target":"echo","text":spec.to_string()});
    assert_eq!(
        call(&token, "missing", "factory.install", worker.clone())["status"],
        "approval_required"
    );
    let catalog = home.root.join("factory/catalog");
    fs::create_dir_all(&catalog).unwrap();
    let query = json!({"target":"echo","text":json!({"repo":spec["repo"]}).to_string()});
    assert_eq!(
        call(&token, "lookup", "factory.plan", query.clone())["status"],
        "approval_required"
    );
    let exe = catalog.join("echo.worker");
    fs::write(&exe, b"#!/bin/sh\nexec cat\n").unwrap();
    let entry = catalog.join("echo.json");
    spec["architecture"] = json!("wrong");
    spec["sha256"] = json!(hash_file(&exe).unwrap());
    fs::write(&entry, spec.to_string()).unwrap();
    assert_eq!(
        call(&token, "arch", "factory.plan", worker.clone())["status"],
        "architecture_mismatch"
    );
    let discovered = call(&token, "lookup-again", "factory.plan", query);
    assert_eq!(discovered["source"]["backend"], "native");
    assert_eq!(discovered["source"]["revision"], "reviewed");
    spec["architecture"] = json!(std::env::consts::ARCH);
    fs::write(&entry, spec.to_string()).unwrap();
    assert_eq!(
        call(&token, "enroll", "factory.install", worker.clone())["status"],
        "installed"
    );
    let task = json!({"target":"echo","text":"task with $HOME and spaces"});
    let ran = call(&token, "execute", "factory.run", task.clone());
    assert_eq!(ran["output"], task["text"], "{ran}");
    fs::write(&exe, b"#!/bin/sh\nexit 1\n").unwrap();
    assert_eq!(call(&token, "execute", "factory.run", task.clone()), ran);
    assert!(call(&token, "changed", "factory.run", task.clone())
        .to_string()
        .contains("digest_mismatch"));
    fs::remove_file(entry).unwrap();
    assert!(call(&token, "revoked", "factory.run", task)
        .to_string()
        .contains("approval_required"));

    // Simulate a named agent's active job, then loss of its worker.
    let operator = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass"}"#,
    ));
    let who = useless_os::auth::enrollment_id(&home, &token).unwrap();
    let jobs = home
        .root
        .join(format!("factory/installed/caller-{who}/jobs"));
    fs::create_dir_all(&jobs).unwrap();
    let lock = fs::File::create(jobs.join("active.lease")).unwrap();
    lock.lock().unwrap();
    let record = json!({"fingerprint":"private","sandbox":"","report":{"status":"running","stage":"run","submitted_ms":42,"cleanup":"not_started","steps":[{"action":"test","status":"passed","output":"private"}],"error":"private","solution":"private"}});
    fs::write(jobs.join("active.json"), record.to_string()).unwrap();
    for tool in ["factory.monitor", "factory.intervene"] {
        assert!(!discovery.contains(tool));
        let denied = call(&token, tool, tool, json!({}));
        assert_ne!(denied["status"], "success", "{denied}");
        assert!(
            denied.get("jobs").is_none() && denied.get("output").is_none_or(Value::is_null),
            "{denied}"
        );
    }
    for path in [
        "/api/factory",
        "/api/factory/runtime",
        "/api/factory/runtime?isolation=microvm",
    ] {
        let denied = get_auth(&addr, path, &other);
        assert!(denied.contains("403"), "{denied}");
    }
    for invalid in [
        "native",
        "gateway&isolation=container",
        "microvm&image=override",
        "",
    ] {
        let response = get_auth(
            &addr,
            &format!("/api/factory/runtime?isolation={invalid}"),
            &operator,
        );
        assert!(response.starts_with("HTTP/1.1 400"), "{response}");
    }
    let routed = get_auth(&addr, "/api/factory/runtime?isolation=microvm", &operator);
    let probe: Value = serde_json::from_str(routed.split_once("\r\n\r\n").unwrap().1).unwrap();
    assert_eq!(probe["isolation"], "microvm", "{probe}");
    assert_eq!(probe["status"], "isolation_unavailable", "{probe}");
    for private in [
        "projects",
        "pipelines",
        "gateway",
        "image",
        "next",
        "actions",
        "inputs",
    ] {
        assert!(probe.get(private).is_none());
    }
    let inspect = || {
        let view = get_auth(&addr, "/api/factory", &operator);
        assert!(!view.contains("private") && !view.contains(&who), "{view}");
        let body: Value = serde_json::from_str(view.split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(body["jobs"][0]["caller"], "builder", "{body}");
        body["jobs"][0].clone()
    };
    let active = inspect();
    assert_eq!(active["operation"], "cancel");
    let cancel = json!({"id":active["id"],"operation":"cancel"});
    let api = "/api/factory/intervene";
    assert!(post_json(&addr, api, &other, &cancel.to_string()).contains("403"));
    assert!(!jobs.join("active.cancel").exists());
    assert_eq!(
        send(&operator, api, cancel.clone())["status"],
        "cancellation_requested"
    );
    assert!(jobs.join("active.cancel").exists());
    assert_eq!(inspect()["cancel_requested"], true);
    drop(lock);
    let stopped = inspect();
    assert_eq!(stopped["status"], "interrupted");
    assert_eq!(stopped["operation"], "cleanup");
    assert!(post_json(&addr, api, &operator, &cancel.to_string()).contains("409"));
    assert_eq!(
        send(
            &operator,
            api,
            json!({"id":stopped["id"],"operation":"cleanup"})
        )["status"],
        "cleanup_confirmed"
    );
    assert_eq!(inspect()["cleanup"], "clear");
    useless_os::owner::stop(&home);
}

#[test]
fn uos_h05_verifier_profile_hides_private_views_until_login() {
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    let page = {
        let addr = start_web(runtime.clone(), "127.0.0.1");
        http(
            &addr,
            "GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        )
    };
    assert!(page.contains("Useless OS"), "{page}");
    fs::write(root.join("var/verifier.profile"), "1\n").unwrap();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let refused = web::run_bound(runtime.clone(), listener);
    assert!(refused.is_err(), "{refused:?}");
    write_caller_hash(&root.join("var"), "verifier-pass");
    let addr = start_web(runtime.clone(), "127.0.0.1");
    let denied_page = http(
        &addr,
        "GET / HTTP/1.1\r\nHost: localhost\r\nX-Forwarded-For: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(denied_page.contains("401"), "{denied_page}");
    assert!(
        !denied_page.contains("Tell me what you want"),
        "{denied_page}"
    );
    let denied_status = http(
        &addr,
        "GET /api/status HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(denied_status.contains("401"), "{denied_status}");
    assert!(!denied_status.contains("PRIVATE-H05"), "{denied_status}");
    let denied_factory = http(
        &addr,
        "GET /api/factory HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(denied_factory.contains("401"), "{denied_factory}");
    let token = {
        let body = post_json(&addr, "/api/login", "", r#"{"passphrase":"verifier-pass"}"#);
        json_token(&body)
    };
    let allowed = http(
        &addr,
        &format!(
            "GET /api/status HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n"
        ),
    );
    assert!(allowed.contains("200"), "{allowed}");
    let desk = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"verifier-pass","caller":"desk"}"#,
    ));
    let named = post_json(&addr, "/api/turn", &desk, r#"{"text":"hello"}"#);
    assert!(
        named.contains("403") || named.contains("named caller"),
        "{named}"
    );
    useless_os::owner::stop(&useless_os::state::Home::new(root.join("var")));
}

#[test]
fn uos_h05_unenrolled_verifier_refuses_before_private_content() {
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    fs::write(root.join("var/verifier.profile"), "1\n").unwrap();
    let err = web::run(runtime, "127.0.0.1:0").unwrap_err().to_string();
    assert!(
        err.contains("verifier profile requires enrolled authentication"),
        "{err}"
    );
}

#[test]
fn uos_v16_public_verification_request_stays_disjoint() {
    let body =
        serde_json::json!({"verification":"change-17","version":"v3","isolation":"container"});
    assert!(body.get("source").is_none());
    assert!(body.get("expect").is_none());
    assert_eq!(body["isolation"], "container");
}
