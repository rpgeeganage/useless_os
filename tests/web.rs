use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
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
    assert!(page.contains("Tell me what you want"), "{page}");
    assert!(page.contains("Console"), "{page}");
    assert!(page.contains("Owning mind"), "{page}");
    assert!(page.contains("banner"), "{page}");
    assert!(page.contains("viewer"), "{page}");
    assert!(page.contains("Camera"), "{page}");
    assert!(page.contains("browse-open"), "{page}");
    assert!(page.contains("allow-scripts"), "{page}");
    assert!(page.contains("/device/world"), "{page}");
    assert!(page.contains("Caller passphrase"), "{page}");
    assert!(page.contains("id=\"passphrase\""), "{page}");

    let script = http(
        &addr,
        "GET /app.js HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(script.contains("/api/login"), "{script}");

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

    let get = format!(
        r#"{{"jsonrpc":"2.0","id":2,"method":"GetTask","params":{{"id":"{task_id}"}}}}"#
    );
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
    assert!(caller_a2a.contains("stub heard: caller turn"), "{caller_a2a}");
    let history = fs::read_to_string(root.join("var/mind/callers/desk-agent/history.jsonl")).unwrap();
    assert!(history.contains("caller turn"), "{history}");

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
