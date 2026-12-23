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
