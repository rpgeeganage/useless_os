use crate::runtime::{Runtime, RuntimeError};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

const INDEX: &str = include_str!("../web/index.html");
const CSS: &str = include_str!("../web/app.css");
const JS: &str = include_str!("../web/app.js");
const WTERM_JS: &str = include_str!("../web/vendor/wterm.js");
const WTERM_CSS: &str = include_str!("../web/vendor/wterm.css");

struct Session {
    runtime: Runtime,
    busy: AtomicBool,
}

#[derive(Deserialize)]
struct TurnBody {
    text: String,
}

pub fn listen_addr(flag: Option<&str>) -> String {
    if let Some(value) = flag {
        return value.to_string();
    }
    std::env::var("USELESS_WEB_LISTEN").unwrap_or_else(|_| "127.0.0.1:8787".into())
}

pub fn run(runtime: Runtime, listen: &str) -> Result<String, RuntimeError> {
    runtime.current_bundle()?;
    crate::owner::ensure(&runtime)?;
    let server = Server::http(listen).map_err(|err| RuntimeError::Message(err.to_string()))?;
    println!("web http://{listen}");
    let session = Arc::new(Session {
        runtime,
        busy: AtomicBool::new(false),
    });
    for request in server.incoming_requests() {
        let session = Arc::clone(&session);
        thread::spawn(move || handle(session, request));
    }
    Ok("web closed".into())
}

fn handle(session: Arc<Session>, mut request: Request) {
    let path = request.url().split('?').next().unwrap_or("/");
    let method = request.method().clone();
    let response = match (method, path) {
        (Method::Get, "/") => html(INDEX),
        (Method::Get, "/app.css") => asset("text/css; charset=utf-8", CSS),
        (Method::Get, "/app.js") => asset("text/javascript; charset=utf-8", JS),
        (Method::Get, "/vendor/wterm.js") => asset("text/javascript; charset=utf-8", WTERM_JS),
        (Method::Get, "/vendor/wterm.css") => asset("text/css; charset=utf-8", WTERM_CSS),
        (Method::Get, "/api/status") => json_ok(status(&session)),
        (Method::Get, "/api/history") => json_ok(history(&session)),
        (Method::Get, "/api/events") => json_ok(events(&session, request.url())),
        (Method::Get, "/api/hello") => json_ok(hello(&session)),
        (Method::Post, "/api/turn") => match read_body(&mut request) {
            Ok(body) => turn(&session, &body),
            Err(err) => json_err(400, &err),
        },
        _ => json_err(404, "not found"),
    };
    let _ = request.respond(response);
}

fn turn(session: &Session, body: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    let parsed: TurnBody = match serde_json::from_str(body) {
        Ok(value) => value,
        Err(_) => return json_err(400, "send JSON with a text field"),
    };
    let text = parsed.text.trim();
    if text.is_empty() {
        return json_err(400, "user prompt is required");
    }
    if text == "quit" || text == "exit" {
        return json_ok(json!({
            "reply": "The web console stays open. Close this page when you are done."
        }));
    }
    if session
        .busy
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return json_err(409, "the mind is already answering");
    }
    let result = crate::owner::turn(&session.runtime, text);
    session.busy.store(false, Ordering::SeqCst);
    match result {
        Ok(reply) => json_ok(json!({ "reply": reply })),
        Err(err) => json_err(500, &err.to_string()),
    }
}

fn status(session: &Session) -> Value {
    let bundle = session.runtime.current_bundle().ok();
    json!({
        "booted": bundle.as_ref().map(|item| item.bundle_hash.clone()),
        "driver": bundle.as_ref().map(|item| item.llm.driver.clone()),
        "model": bundle.as_ref().map(|item| item.llm.model.name.clone()),
        "busy": session.busy.load(Ordering::SeqCst) || crate::owner::busy(&session.runtime),
        "time": fact(session, "time.read"),
        "health": fact(session, "health.read"),
        "disk": fact(session, "disk.read"),
        "network": fact(session, "net.status"),
        "guests": fact(session, "guest.list"),
        "self": fact(session, "self.read"),
        "frontier_ready": crate::llm::frontier_ready(&session.runtime.home),
        "frontier_notice": crate::banner::frontier_notice(crate::llm::frontier_ready(&session.runtime.home)),
        "banner": crate::banner::ART,
    })
}

fn hello(session: &Session) -> Value {
    let attached = crate::events::attached_names(&session.runtime.home);
    json!({
        "banner": crate::banner::ART,
        "frontier_ready": crate::llm::frontier_ready(&session.runtime.home),
        "frontier_notice": crate::banner::frontier_notice(crate::llm::frontier_ready(&session.runtime.home)),
        "attached": attached,
        "hello": crate::banner::hello(crate::llm::frontier_ready(&session.runtime.home), &attached),
    })
}

fn events(session: &Session, url: &str) -> Value {
    let after = url
        .split("after=")
        .nth(1)
        .and_then(|value| value.split('&').next())
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0);
    let events = crate::owner::events(&session.runtime, after).unwrap_or_default();
    json!({ "events": events })
}

fn history(session: &Session) -> Value {
    let turns = crate::owner::history(&session.runtime).unwrap_or_default();
    json!({ "turns": turns })
}

fn fact(session: &Session, action: &str) -> Value {
    match session.runtime.execute(action, None, None) {
        Ok(text) => serde_json::from_str(&text).unwrap_or(Value::String(text)),
        Err(err) => json!({ "error": err.to_string() }),
    }
}

fn read_body(request: &mut Request) -> Result<String, String> {
    let mut body = String::new();
    request
        .as_reader()
        .read_to_string(&mut body)
        .map_err(|err| err.to_string())?;
    Ok(body)
}

fn html(body: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    asset("text/html; charset=utf-8", body)
}

fn asset(kind: &str, body: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_string(body).with_header(header("Content-Type", kind))
}

fn json_ok(value: Value) -> Response<std::io::Cursor<Vec<u8>>> {
    json_response(200, value)
}

fn json_err(code: u16, message: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    json_response(code, json!({ "error": message }))
}

fn json_response(code: u16, value: Value) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_string(value.to_string())
        .with_status_code(StatusCode(code))
        .with_header(header("Content-Type", "application/json; charset=utf-8"))
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).unwrap()
}
