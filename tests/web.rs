use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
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

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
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
        } else if path.file_name().and_then(|name| name.to_str()) == Some("history.jsonl") {
            out.push_str(&fs::read_to_string(path).unwrap_or_default());
        }
    }
    out
}

fn http(addr: &str, request: &str) -> String {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream.write_all(request.as_bytes()).unwrap();
    let mut body = String::new();
    stream.read_to_string(&mut body).unwrap();
    body
}

#[test]
fn web_console_serves_the_ui_and_runs_a_stub_turn() {
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    let port = free_port();
    let addr = format!("127.0.0.1:{port}");
    let listen = addr.clone();
    thread::spawn(move || {
        let _ = web::run(runtime, &listen);
    });

    let mut last = String::new();
    for _ in 0..50 {
        if TcpStream::connect(&addr).is_ok() {
            break;
        }
        thread::sleep(Duration::from_millis(20));
        last = "server did not start".into();
    }

    let page = http(
        &addr,
        "GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(page.contains("Useless OS"), "{page}{last}");
    assert!(page.contains("/logo.svg"), "{page}{last}");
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

    let hello = http(
        &addr,
        "GET /api/hello HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(hello.contains("owning mind"), "{hello}");
    assert!(hello.contains("not connected to a bigger LLM"), "{hello}");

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
    let port = free_port();
    let addr = format!("127.0.0.1:{port}");
    let listen = addr.clone();
    thread::spawn(move || {
        let _ = web::run(runtime, &listen);
    });

    for _ in 0..50 {
        if TcpStream::connect(&addr).is_ok() {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }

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
    let port = free_port();
    let addr = format!("127.0.0.1:{port}");
    let listen = addr.clone();
    thread::spawn(move || {
        let _ = web::run(runtime, &listen);
    });

    for _ in 0..50 {
        if TcpStream::connect(&addr).is_ok() {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }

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
    let history = caller_histories(&root.join("var/mind/callers"));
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
    let port = free_port();
    let addr = format!("127.0.0.1:{port}");
    let listen = format!("0.0.0.0:{port}");
    thread::spawn(move || {
        let _ = web::run(runtime, &listen);
    });

    for _ in 0..50 {
        if TcpStream::connect(&addr).is_ok() {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }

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
    let port = free_port();
    let addr = format!("127.0.0.1:{port}");
    let listen = addr.clone();
    thread::spawn(move || {
        let _ = web::run(runtime, &listen);
    });
    for _ in 0..50 {
        if TcpStream::connect(&addr).is_ok() {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }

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
    fs::write(root.join("var/mind/secret.pending"), "smtp\n").unwrap();
    let pending = http(
        &addr,
        "GET /api/secret HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(pending.contains("\"pending\":\"smtp\""), "{pending}");
    assert!(!pending.contains("agent-smtp-secret"), "{pending}");
    let payload = r#"{"value":"chat-smtp-secret"}"#;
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

fn wait_http(addr: &str) {
    for _ in 0..50 {
        if TcpStream::connect(addr).is_ok() {
            return;
        }
        thread::sleep(Duration::from_millis(20));
    }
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
fn web_protocol_isolates_callers_and_checks_sessions() {
    let root = temp_root();
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    write_caller_hash(&root.join("var"), "caller-pass");
    let port = free_port();
    let addr = format!("127.0.0.1:{port}");
    let listen = addr.clone();
    thread::spawn(move || {
        let _ = web::run(runtime, &listen);
    });
    wait_http(&addr);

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
    let port = free_port();
    let addr = format!("127.0.0.1:{port}");
    let listen = addr.clone();
    thread::spawn(move || {
        let _ = web::run(runtime, &listen);
    });
    for _ in 0..50 {
        if TcpStream::connect(&addr).is_ok() {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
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
    let first_id = useless_os::auth::enrollment_id(
        &useless_os::state::Home::new(root.join("var")),
        &desk,
    )
    .unwrap();
    let rotated = json_token(&post_json(
        &addr,
        "/api/login",
        "",
        r#"{"passphrase":"caller-pass","caller":"desk"}"#,
    ));
    let same_id = useless_os::auth::enrollment_id(
        &useless_os::state::Home::new(root.join("var")),
        &rotated,
    )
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
    let new_id = useless_os::auth::enrollment_id(
        &useless_os::state::Home::new(root.join("var")),
        &reused,
    )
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
        "{}",
        format!(
            r#"{{"jsonrpc":"2.0","id":3,"method":"session/prompt","params":{{"sessionId":"{session_id}","prompt":"what can you do"}}}}"#
        )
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
    let port = free_port();
    let addr = format!("127.0.0.1:{port}");
    let listen = addr.clone();
    thread::spawn(move || {
        let _ = web::run(peer, &listen);
    });
    wait_http(&addr);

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
    let matched = caller_map
        .as_object()
        .map(|items| {
            items.values().any(|value| {
                value.as_str() == Some(peer_token)
                    || value.get("token").and_then(|token| token.as_str()) == Some(peer_token)
            })
        })
        .unwrap_or(false);
    assert!(matched);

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
    let port = free_port();
    let addr = format!("127.0.0.1:{port}");
    let listen = addr.clone();
    thread::spawn(move || {
        let _ = web::run(runtime, &listen);
    });
    wait_http(&addr);
    let card = http(
        &addr,
        "GET /.well-known/agent-card.json HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(card.contains("200") || card.contains("useless") || card.contains("name"), "{card}");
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
    let _ = post_json(&addr, "/api/callers/revoke", &operator, r#"{"name":"bench"}"#);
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
    let port = free_port();
    let addr = format!("127.0.0.1:{port}");
    let listen = addr.clone();
    thread::spawn(move || {
        let _ = web::run(runtime, &listen);
    });
    wait_http(&addr);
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
    assert!(observed.contains("Attached") || observed.contains("observations"), "{observed}");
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
        conflict.contains("PERMISSION_DENIED") || conflict.contains("conflict") || conflict.contains("changed payload"),
        "{conflict}"
    );
    useless_os::owner::stop(&useless_os::state::Home::new(root.join("var")));
}
