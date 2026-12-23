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
const LOGO: &str = include_str!("../web/logo.svg");
const WTERM_JS: &str = include_str!("../web/vendor/wterm.js");
const WTERM_CSS: &str = include_str!("../web/vendor/wterm.css");

struct Session {
    runtime: Runtime,
    busy: AtomicBool,
    listen: String,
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
    crate::discover::advertise(&runtime.home, listen);
    let server = Server::http(listen).map_err(|err| RuntimeError::Message(err.to_string()))?;
    println!("web http://{listen}");
    let session = Arc::new(Session {
        runtime,
        busy: AtomicBool::new(false),
        listen: listen.to_string(),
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
    let protected = !matches!(
        (method.clone(), path),
        (Method::Get, "/")
            | (Method::Get, "/app.css")
            | (Method::Get, "/app.js")
            | (Method::Get, "/logo.svg")
            | (Method::Get, "/vendor/wterm.js")
            | (Method::Get, "/vendor/wterm.css")
            | (Method::Get, "/api/hello")
            | (Method::Post, "/api/login")
            | (Method::Get, "/.well-known/agent-card.json")
    );
    if protected && !caller_ok(&session, &request) {
        let _ = request.respond(json_err(401, "caller authentication is required"));
        return;
    }
    let token = request_token(&request);
    if crate::auth::named_token(&session.runtime.home, &token)
        && !crate::identity::named_route_allowed(path)
    {
        let _ = request.respond(json_err(403, "named caller is limited to protocol endpoints"));
        return;
    }
    let response = match (method, path) {
        (Method::Get, "/") => html(INDEX),
        (Method::Get, "/app.css") => asset("text/css; charset=utf-8", CSS),
        (Method::Get, "/app.js") => asset("text/javascript; charset=utf-8", JS),
        (Method::Get, "/logo.svg") => asset("image/svg+xml; charset=utf-8", LOGO),
        (Method::Get, "/vendor/wterm.js") => asset("text/javascript; charset=utf-8", WTERM_JS),
        (Method::Get, "/vendor/wterm.css") => asset("text/css; charset=utf-8", WTERM_CSS),
        (Method::Get, "/api/status") => json_ok(status(&session)),
        (Method::Get, "/api/secret") => json_ok(secret_pending(&session)),
        (Method::Post, "/api/secret") => match read_body(&mut request) {
            Ok(body) => provide_secret(&session, &body),
            Err(err) => json_err(400, &err),
        },
        (Method::Get, "/api/history") => json_ok(history(&session)),
        (Method::Get, "/api/events") => json_ok(events(&session, request.url())),
        (Method::Get, "/api/hello") => json_ok(hello(&session)),
        (Method::Get, "/.well-known/agent-card.json") => json_ok(crate::a2a::agent_card_for(
            &session.runtime,
            &request_base(&request),
            auth_required(&session),
        )),
        (Method::Get, "/api/agent") => json_ok(crate::a2a::agent_card_for(
            &session.runtime,
            &request_base(&request),
            auth_required(&session),
        )),
        (Method::Get, "/a2c/tools") => json_ok(crate::caller::with_remote_body(|| {
            crate::a2c::tools(&session.runtime)
        })),
        (Method::Post, "/a2a") => match read_body(&mut request) {
            Ok(body) => {
                let caller = request_caller(&session, &request);
                if a2a_needs_mind(&body) {
                    mind_json(&session, || {
                        crate::caller::with_channel(Some("a2a".into()), || {
                            crate::caller::with_caller(caller, || {
                                crate::a2a::handle(&session.runtime, &body)
                            })
                        })
                    })
                } else {
                    json_ok(crate::caller::with_channel(Some("a2a".into()), || {
                        crate::caller::with_caller(caller, || {
                            crate::a2a::handle(&session.runtime, &body)
                        })
                    }))
                }
            }
            Err(err) => json_err(400, &err),
        },
        (Method::Post, "/acp") => match read_body(&mut request) {
            Ok(body) => {
                let caller = request_caller(&session, &request);
                if acp_needs_mind(&body) {
                    mind_json(&session, || {
                        crate::caller::with_channel(Some("acp".into()), || {
                            crate::caller::with_caller(caller, || {
                                crate::acp::handle_http(&session.runtime, &body)
                            })
                        })
                    })
                } else {
                    json_ok(crate::caller::with_channel(Some("acp".into()), || {
                        crate::caller::with_caller(caller, || {
                            crate::acp::handle_http(&session.runtime, &body)
                        })
                    }))
                }
            }
            Err(err) => json_err(400, &err),
        },
        (Method::Post, "/a2c") => match read_body(&mut request) {
            Ok(body) => {
                let caller = request_caller(&session, &request);
                json_ok(crate::caller::with_channel(Some("a2c".into()), || {
                    crate::caller::with_caller(caller, || {
                        crate::caller::with_remote_body(|| {
                            crate::a2c::handle(&session.runtime, &body)
                        })
                    })
                }))
            }
            Err(err) => json_err(400, &err),
        },
        (Method::Post, "/api/login") => match read_body(&mut request) {
            Ok(body) => login(&session, &body),
            Err(err) => json_err(400, &err),
        },
        (Method::Get, "/api/features") => json_ok(crate::capacity::board(&session.runtime.home)),
        (Method::Get, "/api/agents") => json_ok(agent_channel(&session, &request)),
        (Method::Post, "/api/callers") => match read_body(&mut request) {
            Ok(body) => issue_caller_http(&session, &body),
            Err(err) => json_err(400, &err),
        },
        (Method::Post, "/api/callers/revoke") => match read_body(&mut request) {
            Ok(body) => revoke_caller_http(&session, &body),
            Err(err) => json_err(400, &err),
        },
        (Method::Get, "/api/world") => json_ok(world_map(&session)),
        (Method::Get, "/api/view") => json_ok(view(&session)),
        (Method::Get, "/api/files") => files(&session, request.url()),
        (Method::Get, "/api/media") => media(&session, request.url()),
        (Method::Get, "/api/show") => show_media(&session, request.url()),
        (Method::Get, "/api/browse") => browse(&session, request.url()),
        (Method::Get, "/api/browse/frame") => browse_frame(&session),
        (Method::Get, "/api/open") => open_page(&session, request.url()),
        (Method::Get, "/api/cam/frame") => camera_frame(&session),
        (Method::Get, "/api/screen") => screen(&session),
        (Method::Post, "/api/turn") => match read_body(&mut request) {
            Ok(body) => turn(&session, &body),
            Err(err) => json_err(400, &err),
        },
        _ => json_err(404, "not found"),
    };
    let _ = request.respond(response);
}

fn login(session: &Session, body: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    let parsed: serde_json::Value = match serde_json::from_str(body) {
        Ok(value) => value,
        Err(_) => return json_err(400, "send JSON with a passphrase field"),
    };
    let pass = parsed
        .get("passphrase")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .trim();
    if !crate::auth::enabled(&session.runtime.home) {
        if auth_required(session) {
            return json_err(
                401,
                "set a caller passphrase and enable authentication before using this listener",
            );
        }
        return json_ok(json!({ "ok": true, "auth": false }));
    }
    if !crate::auth::check(&session.runtime.home, pass) {
        return json_err(401, "caller authentication failed");
    }
    let caller = parsed
        .get("caller")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if let Some(name) = caller {
        return match crate::auth::issue_caller(&session.runtime.home, name) {
            Ok(issued) => {
                let token = issued
                    .rsplit_once(" token ")
                    .map(|(_, token)| token.to_string())
                    .unwrap_or_default();
                json_ok(json!({ "ok": true, "auth": true, "caller": name, "token": token }))
            }
            Err(err) => json_err(400, &err),
        };
    }
    match crate::auth::ensure_web_token(&session.runtime.home) {
        Ok(token) => {
            json_ok(json!({ "ok": true, "auth": true, "token": token })).with_header(header(
                "Set-Cookie",
                &format!("useless_web={token}; HttpOnly; SameSite=Strict; Path=/"),
            ))
        }
        Err(err) => json_err(500, &err),
    }
}

fn auth_required(session: &Session) -> bool {
    crate::auth::required(&session.runtime.home, &session.listen)
}

fn caller_ok(session: &Session, request: &Request) -> bool {
    if !auth_required(session) {
        return true;
    }
    if !crate::auth::enabled(&session.runtime.home) {
        return false;
    }
    crate::auth::token_accepted(&session.runtime.home, &request_token(request))
}

fn request_caller(session: &Session, request: &Request) -> Option<String> {
    crate::auth::enrollment_id(&session.runtime.home, &request_token(request))
}

fn request_token(request: &Request) -> String {
    let header = request
        .headers()
        .iter()
        .find(|header| header.field.equiv("Authorization"))
        .map(|header| header.value.as_str().to_string())
        .unwrap_or_default();
    let bearer = header
        .strip_prefix("Bearer ")
        .or_else(|| header.strip_prefix("bearer "))
        .unwrap_or("")
        .trim();
    if !bearer.is_empty() {
        return bearer.to_string();
    }
    let cookies = request
        .headers()
        .iter()
        .find(|header| header.field.equiv("Cookie"))
        .map(|header| header.value.as_str().to_string())
        .unwrap_or_default();
    for part in cookies.split(';') {
        if let Some(value) = part.trim().strip_prefix("useless_web=") {
            return value.trim().to_string();
        }
    }
    String::new()
}

fn request_base(request: &Request) -> String {
    let host = request
        .headers()
        .iter()
        .find(|header| header.field.equiv("Host"))
        .map(|header| header.value.as_str().to_string())
        .unwrap_or_else(|| "127.0.0.1:8787".into());
    format!("http://{host}")
}

fn a2a_needs_mind(body: &str) -> bool {
    let parsed: Value = serde_json::from_str(body).unwrap_or(json!({}));
    match parsed.get("method").and_then(|value| value.as_str()) {
        Some("SendMessage" | "message/send") => true,
        None => parsed.get("message").is_some(),
        _ => false,
    }
}

fn acp_needs_mind(body: &str) -> bool {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|parsed| {
            parsed
                .get("method")
                .and_then(|value| value.as_str())
                .map(|method| method == "session/prompt")
        })
        .unwrap_or(false)
}

fn mind_json(
    session: &Session,
    work: impl FnOnce() -> Value,
) -> Response<std::io::Cursor<Vec<u8>>> {
    if session
        .busy
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return json_err(409, "the mind is already answering");
    }
    let value = work();
    session.busy.store(false, Ordering::SeqCst);
    json_ok(value)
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
        "wifi": fact(session, "wifi.status"),
        "mail": fact(session, "mail.status"),
        "secrets": fact(session, "secret.status"),
        "guests": fact(session, "guest.list"),
        "self": fact(session, "self.read"),
        "frontier_ready": crate::llm::frontier_ready(&session.runtime.home),
        "frontier_notice": crate::banner::frontier_notice(crate::llm::frontier_ready(&session.runtime.home)),
        "capacity_notice": crate::capacity::notice(&session.runtime.home),
        "banner": crate::banner::ART,
    })
}

fn world_map(session: &Session) -> Value {
    let home = &session.runtime.home;
    json!({
        "self": fact(session, "self.read"),
        "patrol": crate::patrol::snapshot(home).ok(),
        "world": crate::world::load_facts(home).unwrap_or_default(),
        "reminders": crate::remind::load(home).unwrap_or_default(),
        "gaps": crate::world::load_gaps(home).unwrap_or_default(),
        "watch": crate::world::load_watch(home).unwrap_or_default(),
        "devices": crate::events::attached_names(home),
    })
}

fn agent_channel(session: &Session, request: &Request) -> Value {
    let base = request_base(request);
    let callers = crate::auth::list_callers(&session.runtime.home)
        .ok()
        .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
        .unwrap_or_default();
    json!({
        "listen": session.listen,
        "public": crate::auth::listen_is_public(&session.listen),
        "advertise": crate::auth::listen_is_public(&session.listen),
        "auth_required": auth_required(session),
        "auth_enabled": crate::auth::enabled(&session.runtime.home),
        "card": format!("{base}/.well-known/agent-card.json"),
        "doors": [
            {
                "name": "A2A",
                "path": "/a2a",
                "url": format!("{base}/a2a"),
                "role": "Ask the owning mind"
            },
            {
                "name": "ACP",
                "path": "/acp",
                "url": format!("{base}/acp"),
                "role": "Drive one editor session with the owning mind"
            },
            {
                "name": "A2C",
                "path": "/a2c",
                "url": format!("{base}/a2c"),
                "role": "Run typed body actions. There is no shell"
            }
        ],
        "callers": callers,
        "stdio_acp": "useless acp"
    })
}

fn issue_caller_http(session: &Session, body: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    let parsed: Value = match serde_json::from_str(body) {
        Ok(value) => value,
        Err(_) => return json_err(400, "send JSON with a name field"),
    };
    let name = parsed
        .get("name")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    match crate::auth::issue_caller(&session.runtime.home, name) {
        Ok(issued) => {
            let token = issued
                .rsplit_once(" token ")
                .map(|(_, token)| token.to_string())
                .unwrap_or_default();
            json_ok(json!({ "ok": true, "caller": name.trim(), "token": token }))
        }
        Err(err) => json_err(400, &err),
    }
}

fn revoke_caller_http(session: &Session, body: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    let parsed: Value = match serde_json::from_str(body) {
        Ok(value) => value,
        Err(_) => return json_err(400, "send JSON with a name field"),
    };
    let name = parsed
        .get("name")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    match crate::auth::revoke_caller(&session.runtime.home, name) {
        Ok(text) => json_ok(json!({ "ok": true, "reply": text })),
        Err(err) => json_err(400, &err),
    }
}

fn hello(session: &Session) -> Value {
    let attached = crate::events::attached_names(&session.runtime.home);
    json!({
        "banner": crate::banner::ART,
        "frontier_ready": crate::llm::frontier_ready(&session.runtime.home),
        "frontier_notice": crate::banner::frontier_notice(crate::llm::frontier_ready(&session.runtime.home)),
        "attached": attached,
        "capacity_notice": crate::capacity::notice(&session.runtime.home),
        "auth_required": auth_required(session),
        "hello": crate::banner::hello_with_capacity(
            crate::llm::frontier_ready(&session.runtime.home),
            &attached,
            &crate::capacity::notice(&session.runtime.home),
        ),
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

fn view(session: &Session) -> Value {
    serde_json::to_value(crate::desktop::load_view(&session.runtime.home)).unwrap_or(json!({}))
}

fn files(session: &Session, url: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    let path = query_value(url, "path");
    let target = if path.is_empty() {
        None
    } else {
        Some(path.as_str())
    };
    match crate::desktop::list_files(&session.runtime.home, target) {
        Ok(text) => asset("application/json; charset=utf-8", &text),
        Err(err) => json_err(400, &err),
    }
}

fn show_media(session: &Session, url: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    let path = query_value(url, "path");
    match crate::desktop::media_show(&session.runtime.home, Some(&path)) {
        Ok(text) => json_ok(json!({ "reply": text })),
        Err(err) => json_err(400, &err),
    }
}

fn media(session: &Session, url: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    let path = query_value(url, "path");
    match crate::desktop::media_bytes(&session.runtime.home, &path) {
        Ok(bytes) => {
            let kind = crate::desktop::media_kind(std::path::Path::new(&path))
                .unwrap_or_else(|_| "application/octet-stream".into());
            bytes_ok(&kind, bytes)
        }
        Err(err) => json_err(400, &err),
    }
}

fn browse(session: &Session, url: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    let target = query_value(url, "url");
    let policy = match session.runtime.current_bundle() {
        Ok(bundle) => bundle.policy,
        Err(err) => return json_err(500, &err.to_string()),
    };
    match crate::desktop::browse_view(&session.runtime.home, &policy, Some(&target)) {
        Ok(html) => html_sandboxed(&html),
        Err(err) => json_err(400, &err),
    }
}

fn open_page(session: &Session, url: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    let target = query_value(url, "url");
    let policy = match session.runtime.current_bundle() {
        Ok(bundle) => bundle.policy,
        Err(err) => return json_err(500, &err.to_string()),
    };
    match crate::desktop::open_in_browser(&session.runtime.home, &policy, Some(&target)) {
        Ok(href) => json_ok(json!({ "url": href })),
        Err(err) => json_err(400, &err),
    }
}

fn browse_frame(session: &Session) -> Response<std::io::Cursor<Vec<u8>>> {
    let policy = match session.runtime.current_bundle() {
        Ok(bundle) => bundle.policy,
        Err(err) => return json_err(500, &err.to_string()),
    };
    match crate::desktop::browse_frame(&session.runtime.home, &policy) {
        Ok(bytes) => bytes_ok("image/png", bytes),
        Err(err) => json_err(400, &err),
    }
}

fn camera_frame(session: &Session) -> Response<std::io::Cursor<Vec<u8>>> {
    match crate::desktop::cam_frame(&session.runtime.home) {
        Ok(bytes) => bytes_ok("image/jpeg", bytes),
        Err(err) => json_err(400, &err),
    }
}

fn screen(session: &Session) -> Response<std::io::Cursor<Vec<u8>>> {
    match crate::desktop::screen_snap(&session.runtime.home) {
        Ok(text) => json_ok(json!({ "reply": text })),
        Err(err) => json_err(400, &err),
    }
}

fn query_value(url: &str, key: &str) -> String {
    let query = url.split_once('?').map(|(_, value)| value).unwrap_or("");
    for pair in query.split('&') {
        if let Some(value) = pair.strip_prefix(&format!("{key}=")) {
            return percent_decode(value);
        }
    }
    String::new()
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(byte) = u8::from_str_radix(hex, 16) {
                    out.push(byte);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn fact(session: &Session, action: &str) -> Value {
    match session.runtime.execute(action, None, None) {
        Ok(text) => serde_json::from_str(&text).unwrap_or(Value::String(text)),
        Err(err) => json!({ "error": err.to_string() }),
    }
}

fn secret_pending(session: &Session) -> Value {
    match crate::secret::pending(&session.runtime.home) {
        Some(target) => json!({
            "pending": target,
            "label": crate::secret::label(&target),
        }),
        None => json!({ "pending": null }),
    }
}

fn provide_secret(session: &Session, body: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    let parsed: Value = match serde_json::from_str(body) {
        Ok(value) => value,
        Err(_) => return json_err(400, "send JSON with a value field"),
    };
    let value = parsed
        .get("value")
        .and_then(|item| item.as_str())
        .unwrap_or("");
    match crate::secret::provide(&session.runtime.home, value) {
        Ok(message) => json_ok(json!({ "ok": true, "message": message })),
        Err(err) => json_err(400, &err),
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

fn html_sandboxed(body: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_string(body)
        .with_header(header("Content-Type", "text/html; charset=utf-8"))
        .with_header(header(
            "Content-Security-Policy",
            "sandbox allow-scripts allow-forms; default-src 'none'; script-src http: https: 'unsafe-inline' 'unsafe-eval'; img-src http: https: data:; style-src 'unsafe-inline' http: https:; connect-src http: https:; font-src http: https: data:;",
        ))
}

fn bytes_ok(kind: &str, bytes: Vec<u8>) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_data(bytes).with_header(header("Content-Type", kind))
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
