use crate::runtime::{Runtime, RuntimeError};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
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
    handlers: AtomicUsize,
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

fn refuse_unenrolled_verifier(runtime: &Runtime) -> Result<(), RuntimeError> {
    if crate::auth::verifier_profile(&runtime.home) && !crate::auth::enabled(&runtime.home) {
        return Err(RuntimeError::Message(
            "verifier profile requires enrolled authentication before listening".into(),
        ));
    }
    Ok(())
}

pub fn run(runtime: Runtime, listen: &str) -> Result<String, RuntimeError> {
    refuse_unenrolled_verifier(&runtime)?;
    let listener = std::net::TcpListener::bind(listen)
        .map_err(|err| RuntimeError::Message(err.to_string()))?;
    run_bound(runtime, listener)
}

/// Serve on an already reserved address, including an OS-assigned port.
pub fn run_bound(
    runtime: Runtime,
    listener: std::net::TcpListener,
) -> Result<String, RuntimeError> {
    let listen = listener
        .local_addr()
        .map_err(|err| RuntimeError::Message(err.to_string()))?
        .to_string();
    refuse_unenrolled_verifier(&runtime)?;
    runtime.current_bundle()?;
    crate::owner::ensure(&runtime)?;
    let server = Server::from_listener(listener, None)
        .map_err(|err| RuntimeError::Message(err.to_string()))?;
    crate::discover::advertise(&runtime.home, &listen);
    println!("web http://{listen}");
    let session = Arc::new(Session {
        runtime,
        busy: AtomicBool::new(false),
        handlers: AtomicUsize::new(0),
        listen,
    });
    let service = Arc::downgrade(&session);
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(5));
        let Some(session) = service.upgrade() else {
            break;
        };
        crate::factory::retry_telemetry(&session.runtime.home);
        crate::factory::supervise(&session.runtime.home);
    });
    for request in server.incoming_requests() {
        let path = request.url().split('?').next().unwrap_or("/").to_string();
        let light = matches!(
            path.as_str(),
            "/api/status" | "/api/hello" | "/" | "/app.css" | "/app.js"
        );
        let cap = session
            .runtime
            .home
            .fault_text("http.cap")
            .and_then(|value| value.parse::<usize>().ok())
            .or_else(|| {
                std::env::var("USELESS_HTTP_CAP")
                    .ok()
                    .and_then(|value| value.parse::<usize>().ok())
            })
            .unwrap_or(32);
        if !light && session.handlers.load(Ordering::SeqCst) >= cap {
            let _ = request.respond(json_err(503, "the device is busy"));
            continue;
        }
        if !light {
            session.handlers.fetch_add(1, Ordering::SeqCst);
        }
        let session = Arc::clone(&session);
        thread::spawn(move || {
            struct HandlerGuard {
                session: Arc<Session>,
                light: bool,
            }
            impl Drop for HandlerGuard {
                fn drop(&mut self) {
                    if !self.light {
                        self.session.handlers.fetch_sub(1, Ordering::SeqCst);
                    }
                }
            }
            let _guard = HandlerGuard {
                session: session.clone(),
                light,
            };
            handle(session, request);
        });
    }
    Ok("web closed".into())
}

fn handle(session: Arc<Session>, mut request: Request) {
    let path = request.url().split('?').next().unwrap_or("/").to_string();
    let method = request.method().clone();
    let method_name = match method {
        Method::Get => "GET",
        Method::Post => "POST",
        _ => "OTHER",
    };
    let bearer = request_bearer(&request);
    if crate::eval::remote::handles(&path, &bearer) {
        let response = evaluation(&session.runtime.home, method_name, &mut request, &bearer)
            .with_header(header("Cache-Control", "no-store"))
            .with_header(header("X-Content-Type-Options", "nosniff"));
        let _ = request.respond(response);
        return;
    }
    let verifier = crate::auth::verifier_profile(&session.runtime.home);
    let public_asset = matches!(
        (method.clone(), path.as_str()),
        (Method::Get, "/app.css")
            | (Method::Get, "/app.js")
            | (Method::Get, "/logo.svg")
            | (Method::Get, "/vendor/wterm.js")
            | (Method::Get, "/vendor/wterm.css")
            | (Method::Get, "/api/hello")
            | (Method::Post, "/api/login")
            | (Method::Get, "/.well-known/agent-card.json")
    );
    let protected = if verifier {
        !public_asset
    } else {
        !matches!((method.clone(), path.as_str()), (Method::Get, "/")) && !public_asset
    };
    // Caller-supplied forwarding headers never change the listener identity.
    let token = request_token(&request);
    let identity = crate::identity::resolve(
        &session.runtime.home,
        &token,
        &session.listen,
        "web",
        crate::auth::enabled(&session.runtime.home),
    );
    if protected && (identity.is_unauthenticated() || !caller_ok_identity(&session, &identity)) {
        let _ = request.respond(json_err(401, "caller authentication is required"));
        return;
    }
    if identity.kind == crate::identity::IdentityKind::Named
        && !crate::identity::named_route_allowed_for(method_name, &path)
    {
        let _ = request.respond(json_err(
            403,
            "named caller is limited to protocol endpoints",
        ));
        return;
    }
    let named_caller = identity.named_id();
    let provisioned = named_caller
        .as_deref()
        .map(|id| crate::auth::provisioning_for(&session.runtime.home, id))
        .unwrap_or(false);
    let path = path.as_str();
    let response = crate::caller::with_provisioning(provisioned, || match (method, path) {
        (Method::Get, "/") => html(INDEX),
        (Method::Get, "/app.css") => asset("text/css; charset=utf-8", CSS),
        (Method::Get, "/app.js") => asset("text/javascript; charset=utf-8", JS),
        (Method::Get, "/logo.svg") => asset("image/svg+xml; charset=utf-8", LOGO),
        (Method::Get, "/vendor/wterm.js") => asset("text/javascript; charset=utf-8", WTERM_JS),
        (Method::Get, "/vendor/wterm.css") => asset("text/css; charset=utf-8", WTERM_CSS),
        (Method::Get, "/api/pending") => pending_preview(&session, &identity),
        (Method::Get, "/api/status") => json_ok(status(
            &session,
            request.url() == "/api/status?view=console",
        )),
        (Method::Get, "/api/llm") => llm_status_http(&session),
        (Method::Post, "/api/llm") => match read_body(&mut request) {
            Ok(body) => llm_configure_http(&session, &body),
            Err(err) => body_err(&err),
        },
        (Method::Post, "/api/llm/probe") => llm_probe_http(&session),
        (Method::Get, "/api/secret") => json_ok(secret_pending(&session)),
        (Method::Post, "/api/secret") => match read_body(&mut request) {
            Ok(body) => provide_secret(&session, &body),
            Err(err) => body_err(&err),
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
        (Method::Get, "/a2c/tools" | "/a2c/metrics") => {
            crate::caller::with_channel(Some("a2c".into()), || {
                crate::caller::with_caller(named_caller.clone(), || {
                    crate::caller::with_origin(crate::context::Origin::A2c, || {
                        let actor = match &named_caller {
                            Some(id) => crate::context::Actor::Named(id.clone()),
                            None => crate::context::Actor::Operator,
                        };
                        let runtime =
                            session
                                .runtime
                                .for_request(crate::context::RequestContext::new(
                                    crate::context::Origin::A2c,
                                    actor,
                                ));
                        if path == "/a2c/tools" {
                            return json_ok(crate::a2c::tools(&runtime));
                        }
                        if bearer.is_empty() {
                            return json_err(401, "use a bearer credential");
                        }
                        let data = runtime.execute("factory.metrics", None, None);
                        match data {
                            Err(_) => json_err(403, "metrics unavailable"),
                            Ok(body) => match serde_json::from_str(&body)
                                .ok()
                                .and_then(|v| crate::factory::prometheus(&v).ok())
                            {
                                Some(text) => {
                                    asset("text/plain; version=0.0.4; charset=utf-8", &text)
                                        .with_header(header("Cache-Control", "no-store"))
                                }
                                None => json_err(503, "metrics unavailable"),
                            },
                        }
                    })
                })
            })
        }
        (Method::Post, "/a2a") => match read_body(&mut request) {
            Ok(body) => {
                let caller = named_caller.clone();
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
            Err(err) => body_err(&err),
        },
        (Method::Post, "/acp") => match read_body(&mut request) {
            Ok(body) => {
                let caller = named_caller.clone();
                if acp_needs_mind(&body) {
                    mind_json(&session, || {
                        crate::caller::with_channel(Some("acp".into()), || {
                            crate::caller::with_origin(crate::context::Origin::Acp, || {
                                crate::caller::with_caller(caller, || {
                                    crate::acp::handle_http(&session.runtime, &body)
                                })
                            })
                        })
                    })
                } else {
                    json_ok(crate::caller::with_channel(Some("acp".into()), || {
                        crate::caller::with_origin(crate::context::Origin::Acp, || {
                            crate::caller::with_caller(caller, || {
                                crate::acp::handle_http(&session.runtime, &body)
                            })
                        })
                    }))
                }
            }
            Err(err) => body_err(&err),
        },
        (Method::Post, "/a2c") => match read_body(&mut request) {
            Ok(body) => {
                let caller = named_caller.clone();
                json_ok(crate::caller::with_channel(Some("a2c".into()), || {
                    crate::caller::with_caller(caller.clone(), || {
                        crate::caller::with_origin(crate::context::Origin::A2c, || {
                            let actor = match &caller {
                                Some(id) => crate::context::Actor::Named(id.clone()),
                                None => crate::context::Actor::Operator,
                            };
                            let runtime =
                                session
                                    .runtime
                                    .for_request(crate::context::RequestContext::new(
                                        crate::context::Origin::A2c,
                                        actor,
                                    ));
                            crate::a2c::handle(&runtime, &body)
                        })
                    })
                }))
            }
            Err(err) => body_err(&err),
        },
        (Method::Post, "/api/login") => match read_body(&mut request) {
            Ok(body) => login(&session, &body),
            Err(err) => body_err(&err),
        },
        (Method::Get, "/api/features") => json_ok(crate::capacity::board(&session.runtime.home)),
        (Method::Get, "/api/agents") => json_ok(agent_channel(&session, &request)),
        (Method::Get, "/api/factory") => factory_view(&session, None),
        (Method::Get, "/api/factory/runtime") => factory_view(&session, Some(request.url())),
        (Method::Post, "/api/factory/intervene") => factory_intervene(&session, &mut request),
        (Method::Post, "/api/callers") => match read_body(&mut request) {
            Ok(body) => issue_caller_http(&session, &body),
            Err(err) => body_err(&err),
        },
        (Method::Post, "/api/callers/revoke") => match read_body(&mut request) {
            Ok(body) => revoke_caller_http(&session, &body),
            Err(err) => body_err(&err),
        },
        (Method::Get, "/api/world") => json_ok(world_map(&session)),
        (Method::Get, "/api/view") => json_ok(view(&session)),
        (Method::Get, "/api/files") => files(&session, request.url()),
        (Method::Get, "/api/file") => file_read(&session, request.url()),
        (Method::Get, "/api/media") => media(&session, request.url()),
        (Method::Get, "/api/show") => show_media(&session, request.url()),
        (Method::Get, "/api/browse") => browse(&session, request.url()),
        (Method::Get, "/api/browse/frame") => browse_frame(&session),
        (Method::Get, "/api/open") => open_page(&session, request.url()),
        (Method::Get, "/api/cam/frame") => camera_frame(&session),
        (Method::Get, "/api/screen") => screen(&session),
        (Method::Post, "/api/turn") => match read_body(&mut request) {
            Ok(body) => turn(&session, &body),
            Err(err) => body_err(&err),
        },
        _ => json_err(404, "not found"),
    });
    let _ = request.respond(
        response
            .with_header(header("Cache-Control", "no-store"))
            .with_header(header("X-Content-Type-Options", "nosniff")),
    );
}

fn body_err(err: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    if err.contains("too large") {
        json_err(413, "request body too large")
    } else if err.contains("UTF-8") {
        json_err(400, "request body is not valid UTF-8")
    } else {
        json_err(400, "request body is invalid")
    }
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
            Err(err) => body_err(&err),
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

fn caller_ok_identity(session: &Session, identity: &crate::identity::Identity) -> bool {
    if identity.is_unauthenticated() {
        return false;
    }
    if !auth_required(session) {
        return matches!(
            identity.kind,
            crate::identity::IdentityKind::LocalDevelopment
                | crate::identity::IdentityKind::Operator
                | crate::identity::IdentityKind::Named
        );
    }
    matches!(
        identity.kind,
        crate::identity::IdentityKind::Operator | crate::identity::IdentityKind::Named
    )
}

fn evaluation(
    home: &crate::state::Home,
    method: &str,
    request: &mut Request,
    bearer: &str,
) -> Response<std::io::Cursor<Vec<u8>>> {
    use crate::eval::remote::{handle, Reply};
    let mut body = String::new();
    if method == "POST" && request.url().split('?').next() == Some("/a2c") {
        match read_body(request) {
            Ok(data) => body = data,
            Err(error) => return body_err(&error),
        }
    }
    match handle(home, method, request.url(), bearer, &body) {
        Ok(Reply::Json(value)) => json_ok(value),
        Ok(Reply::Lines { data, cursor, more }) => Response::from_string(data)
            .with_header(header(
                "Content-Type",
                "application/x-ndjson; charset=utf-8",
            ))
            .with_header(header("X-Useless-Next-Cursor", &cursor))
            .with_header(header(
                "X-Useless-Has-More",
                if more { "true" } else { "false" },
            )),
        Err((code, message)) => json_err(code, message),
    }
}

fn request_bearer(request: &Request) -> String {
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
    bearer.to_string()
}

fn request_token(request: &Request) -> String {
    let bearer = request_bearer(request);
    if !bearer.is_empty() {
        return bearer;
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
    let _guard = SessionBusy {
        busy: &session.busy,
    };
    let value = work();
    json_ok(value)
}

struct SessionBusy<'a> {
    busy: &'a AtomicBool,
}

impl Drop for SessionBusy<'_> {
    fn drop(&mut self) {
        self.busy.store(false, Ordering::SeqCst);
    }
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
    let _guard = SessionBusy {
        busy: &session.busy,
    };
    let expected = crate::job::expected_path(text);
    let before = expected
        .as_deref()
        .map(|name| report_file(&session.runtime, name));
    let result = crate::owner::turn(&session.runtime, text);
    match result {
        Ok(reply) => {
            let check = expected.zip(before).map(|(name, before)| {
                let state = match (before, report_file(&session.runtime, &name)) {
                    (_, Err(())) | (Err(()), _) => "unavailable",
                    (_, Ok(None)) => "missing",
                    (Ok(Some(_)), Ok(Some(_))) => "existing",
                    (_, Ok(Some(0))) => "empty",
                    (_, Ok(Some(_))) => "found",
                };
                json!({"name":name, "state":state})
            });
            json_ok(json!({ "reply": reply, "file_check": check }))
        }
        Err(err) => json_err(500, &err.to_string()),
    }
}

// Talk has no A2A job receipt. Observe only a declared, top-level operator
// filename in the same scope as Files. No content, task ID or verdict inferred.
fn report_file(runtime: &Runtime, name: &str) -> Result<Option<u64>, ()> {
    let policy = runtime.current_bundle().map_err(|_| ())?.policy;
    if !policy.can_read("workspace")
        || !policy.allows("dir.list")
        || !runtime.home.load_cwd().map_err(|_| ())?.is_empty()
    {
        return Err(());
    }
    let path = crate::paths::confined_join(
        &runtime.home.owner_workspace_dir(),
        std::path::Path::new(name),
    )
    .map_err(|_| ())?;
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => Ok(Some(meta.len())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        _ => Err(()),
    }
}

fn status(session: &Session, console: bool) -> Value {
    let bundle = session.runtime.current_bundle().ok();
    let mut data = json!({
        "booted": bundle.as_ref().map(|item| item.bundle_hash.clone()),
        "driver": bundle.as_ref().map(|item| item.llm.driver.clone()),
        "model": bundle.as_ref().map(|item| item.llm.model.name.clone()),
        "busy": session.busy.load(Ordering::SeqCst) || crate::owner::busy(&session.runtime),
        "model_state": crate::model::read_status(&session.runtime.home).as_str(),
        "bench": bundle.as_ref().is_some_and(|item| is_bench_policy(&item.policy)),
        "profile": bundle.as_ref().map(|item| action_profile(&item.policy)),
        "evaluation_enabled": crate::eval::collection_enabled(&session.runtime.home).ok(),
        "health": fact(session, "health.read"),
        "disk": fact(session, "disk.read"),
        "network": fact(session, "net.status"),
        "guests": fact(session, "guest.list"),
        "frontier_ready": crate::llm::frontier_ready(&session.runtime.home),
        "frontier_notice": crate::banner::mode_notice(
            bundle
                .as_ref()
                .map(|item| crate::provider::active_mode(&session.runtime.home, item))
                .as_deref()
                .unwrap_or(""),
            crate::llm::frontier_ready(&session.runtime.home),
        ),
        "capacity_notice": crate::capacity::notice(&session.runtime.home),
        "banner": crate::banner::ART,
        "provider": bundle
            .as_ref()
            .map(|item| crate::provider::status(&session.runtime.home, item)),
        "mode": bundle
            .as_ref()
            .map(|item| crate::provider::active_mode(&session.runtime.home, item)),
    });
    // Regular console polling does not need a Wi-Fi scan or account diagnostics.
    if !console {
        for (key, action) in [
            ("time", "time.read"),
            ("wifi", "wifi.status"),
            ("mail", "mail.status"),
            ("secrets", "secret.status"),
            ("self", "self.read"),
        ] {
            data[key] = fact(session, action);
        }
    }
    data
}

fn llm_status_http(session: &Session) -> Response<std::io::Cursor<Vec<u8>>> {
    match session.runtime.current_bundle() {
        Ok(bundle) => json_ok(crate::provider::status(&session.runtime.home, &bundle)),
        Err(err) => json_err(500, &err.to_string()),
    }
}

fn llm_configure_http(session: &Session, body: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    match session.runtime.execute("llm.configure", None, Some(body)) {
        Ok(output) => json_ok(serde_json::from_str(&output).unwrap_or(json!({ "output": output }))),
        Err(err) => json_err(400, &err.to_string()),
    }
}

fn llm_probe_http(session: &Session) -> Response<std::io::Cursor<Vec<u8>>> {
    match session.runtime.execute("llm.probe", None, None) {
        Ok(output) => json_ok(serde_json::from_str(&output).unwrap_or(json!({ "output": output }))),
        Err(err) => json_err(400, &err.to_string()),
    }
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

fn factory_view(session: &Session, probe: Option<&str>) -> Response<std::io::Cursor<Vec<u8>>> {
    let mut result = match probe {
        None => fact(session, "factory.monitor"),
        Some("/api/factory/runtime") => fact(session, "sandbox.status"),
        Some(url) => {
            // Accept only an isolation requirement. Never take engine settings from the UI.
            let isolation = match url.split_once('?').map(|(_, q)| q) {
                Some("isolation=container") => "container",
                Some("isolation=gateway") => "gateway",
                Some("isolation=gvisor") => "gvisor",
                Some("isolation=microvm") => "microvm",
                _ => return json_err(400, "Unknown isolation requirement."),
            };
            for action in ["factory.monitor", "factory.discover", "sandbox.status"] {
                if let Err(denied) = allowed_action(session, action) {
                    return denied;
                }
            }
            let options = json!({"isolation":isolation}).to_string();
            let check = session
                .runtime
                .execute("factory.onboard", Some("runtime"), Some(&options));
            match check
                .ok()
                .and_then(|value| serde_json::from_str::<Value>(&value).ok())
            {
                Some(value) if value["isolation"] == isolation && value["status"].is_string() => {
                    value
                }
                _ => return json_err(403, "Runtime check unavailable."),
            }
        }
    };
    if result.get("error").is_some() {
        return json_err(
            403,
            "Factory view unavailable. Check device policy and state.",
        );
    }
    if probe.is_some() {
        // The console needs readiness flags, never the caller's inventory.
        if let Some(obj) = result.as_object_mut() {
            obj.retain(|k, _| {
                matches!(
                    k.as_str(),
                    "backend"
                        | "isolation"
                        | "jobs_eligible"
                        | "status"
                        | "build"
                        | "inline_python"
                        | "generate_python"
                        | "model_mode"
                )
            });
        }
    }
    json_ok(result)
}

fn factory_intervene(
    session: &Session,
    request: &mut Request,
) -> Response<std::io::Cursor<Vec<u8>>> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Action {
        id: String,
        #[serde(default)]
        operation: String,
        #[serde(default)]
        review: Option<Value>,
    }
    if !request.headers().iter().any(|h| {
        h.field.equiv("Content-Type")
            && h.value.as_str().split(';').next() == Some("application/json")
    }) {
        return json_err(415, "Send an application/json request");
    }
    let body = match read_body(request) {
        Ok(body) => body,
        Err(err) => return body_err(&err),
    };
    let Ok(change) = serde_json::from_str::<Action>(&body) else {
        return json_err(400, "Expected job id and operation");
    };
    let review = change
        .review
        .as_ref()
        .and_then(|value| serde_json::to_string(value).ok());
    if change.id.len() != 24
        || !change.id.bytes().all(|c| c.is_ascii_hexdigit())
        || !(matches!(change.operation.as_str(), "cleanup" | "cancel") || review.is_some())
    {
        return json_err(400, "Unknown job or operation");
    }
    let operation = review.as_deref().unwrap_or(change.operation.as_str());
    let result = session
        .runtime
        .execute("factory.intervene", Some(&change.id), Some(operation));
    match result {
        Ok(raw) => json_ok(serde_json::from_str(&raw).unwrap_or(Value::Null)),
        Err(_) => json_err(
            409,
            "Intervention not confirmed. Refresh the job and check permission and runtime readiness.",
        ),
    }
}

fn agent_channel(session: &Session, request: &Request) -> Value {
    let base = request_base(request);
    let callers = crate::auth::list_callers(&session.runtime.home)
        .ok()
        .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok());
    let policy = session
        .runtime
        .current_bundle()
        .ok()
        .map(|bundle| bundle.policy);
    let allows = |name| policy.as_ref().is_some_and(|p| p.allows(name));
    let deployments = allows("agent.list").then(|| fact(session, "agent.list"));
    let summaries = deployments.as_ref().and_then(Value::as_array).map(|items| {
        items
            .iter()
            .map(|item| {
                json!({
                    "name": item["name"], "kind": item["kind"], "state": item["state"],
                    "architecture": item["architecture"], "pid": item["pid"]
                })
            })
            .collect::<Vec<_>>()
    });
    json!({
        "deployments": summaries,
        "deployment_access": allows("agent.list"),
        "can_issue": allows("caller.add"),
        "can_revoke": allows("caller.revoke"),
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
                "role": "Delegate a task to the resident agent"
            },
            {
                "name": "ACP",
                "path": "/acp",
                "url": format!("{base}/acp"),
                "role": "Start an editor session"
            },
            {
                "name": "A2C",
                "path": "/a2c",
                "url": format!("{base}/a2c"),
                "role": "Run permitted actions directly"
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
    let provisioning = parsed
        .get("provisioning")
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    // Legacy clients explicitly reissue names. Web creation is create-only,
    // including when another operator has just paired the same name.
    let rotate = parsed
        .get("rotate")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    match crate::auth::issue_or_rotate(&session.runtime.home, name, provisioning, rotate) {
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
        "frontier_notice": crate::banner::mode_notice(
            session
                .runtime
                .current_bundle()
                .ok()
                .map(|item| crate::provider::active_mode(&session.runtime.home, &item))
                .as_deref()
                .unwrap_or(""),
            crate::llm::frontier_ready(&session.runtime.home),
        ),
        "attached": attached,
        "capacity_notice": crate::capacity::notice(&session.runtime.home),
        "auth_required": auth_required(session),
        "hello": crate::banner::hello_with_capacity(
            crate::banner::mode_notice(
                session
                    .runtime
                    .current_bundle()
                    .ok()
                    .map(|item| crate::provider::active_mode(&session.runtime.home, &item))
                    .as_deref()
                    .unwrap_or(""),
                crate::llm::frontier_ready(&session.runtime.home),
            ),
            &attached,
            &crate::capacity::notice(&session.runtime.home),
        ),
        "mode": session
            .runtime
            .current_bundle()
            .ok()
            .map(|item| crate::provider::active_mode(&session.runtime.home, &item)),
        "reasoning": session.runtime.current_bundle().ok().map(|item| {
            crate::provider::status(&session.runtime.home, &item)["reasoning"].clone()
        }),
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
    let policy = match session.runtime.current_bundle() {
        Ok(bundle) => bundle.policy,
        Err(err) => return json_err(500, &err.to_string()),
    };
    if !policy.allows("dir.list") || !policy.can_read("workspace") {
        return json_err(403, "listing workspace files is not allowed");
    }
    match crate::desktop::list_files(&session.runtime.home, target) {
        Ok(text) => asset("application/json; charset=utf-8", &text),
        Err(err) => json_err(400, &err),
    }
}

fn file_read(session: &Session, url: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    let path = query_value(url, "path");
    if path.is_empty() {
        return json_err(400, "path is required");
    }
    let policy = match session.runtime.current_bundle() {
        Ok(bundle) => bundle.policy,
        Err(err) => return json_err(500, &err.to_string()),
    };
    if !policy.allows("file.read") || !policy.can_read("workspace") {
        return json_err(403, "reading workspace files is not allowed");
    }
    match session.runtime.execute("file.read", Some(&path), None) {
        Ok(text) => json_ok(json!({ "path": path, "text": text })),
        Err(err) => json_err(400, &err.to_string()),
    }
}

fn allowed_action(
    session: &Session,
    action: &str,
) -> Result<(), Response<std::io::Cursor<Vec<u8>>>> {
    let policy = session
        .runtime
        .current_bundle()
        .map_err(|err| json_err(500, &err.to_string()))?
        .policy;
    if policy.allows(action) {
        Ok(())
    } else {
        Err(json_err(403, "that view is not allowed"))
    }
}

fn show_media(session: &Session, url: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    if let Err(denied) = allowed_action(session, "media.show") {
        return denied;
    }
    let path = query_value(url, "path");
    match crate::desktop::media_show(&session.runtime.home, Some(&path)) {
        Ok(text) => json_ok(json!({ "reply": text })),
        Err(err) => json_err(400, &err),
    }
}

fn media(session: &Session, url: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    if let Err(denied) = allowed_action(session, "media.show") {
        return denied;
    }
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
    if let Err(denied) = allowed_action(session, "browse.open") {
        return denied;
    }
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
    if let Err(denied) = allowed_action(session, "browse.open") {
        return denied;
    }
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
    if let Err(denied) = allowed_action(session, "browse.open") {
        return denied;
    }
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
    if let Err(denied) = allowed_action(session, "cam.snap") {
        return denied;
    }
    match crate::desktop::cam_frame(&session.runtime.home) {
        Ok(bytes) => bytes_ok("image/jpeg", bytes),
        Err(err) => json_err(400, &err),
    }
}

fn screen(session: &Session) -> Response<std::io::Cursor<Vec<u8>>> {
    if let Err(denied) = allowed_action(session, "screen.snap") {
        return denied;
    }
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

fn pending_preview(
    session: &Session,
    identity: &crate::identity::Identity,
) -> Response<std::io::Cursor<Vec<u8>>> {
    if identity.kind == crate::identity::IdentityKind::Named {
        return json_err(403, "named caller is limited to protocol endpoints");
    }
    match crate::approval::inspect(&session.runtime.home) {
        Ok(pending) => json_ok(json!({
            "pending": pending,
            "commands": {
                "inspect": "useless pending",
                "approve": format!("useless approve {}", pending.id),
                "reject": format!("useless reject {}", pending.id)
            },
            "label": "awaiting a decision"
        })),
        Err(_) => json_ok(json!({ "pending": null })),
    }
}

fn secret_pending(session: &Session) -> Value {
    match crate::secret::pending(&session.runtime.home) {
        Some(target) => json!({
            "pending": target,
            "id": crate::secret::pending_id(&session.runtime.home),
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
    let id = parsed.get("id").and_then(|item| item.as_str());
    if crate::secret::pending(&session.runtime.home).is_none() {
        let target = parsed
            .get("target")
            .and_then(|item| item.as_str())
            .unwrap_or("");
        if target == "frontier" {
            if let Err(denied) = allowed_action(session, "llm.configure") {
                return denied;
            }
            if value.trim().is_empty() {
                return json_err(400, "secret is required");
            }
            if let Err(err) =
                crate::state::write_private(&session.runtime.home.frontier_key_path(), value.trim())
            {
                return json_err(500, &err.to_string());
            }
            crate::model::refresh_from_provider(&session.runtime.home);
            return json_ok(json!({ "ok": true, "message": "frontier key stored" }));
        }
    }
    match crate::secret::provide_with_id(&session.runtime.home, value, id) {
        Ok(message) => json_ok(json!({ "ok": true, "message": message })),
        Err(err) => json_err(400, &err),
    }
}

const BODY_LIMIT: usize = 64 * 1024;

fn action_profile(policy: &crate::policy::Policy) -> &'static str {
    if is_bench_policy(policy) {
        return "Bench";
    }
    let development: crate::policy::Policy =
        serde_json::from_str(include_str!("../trusted/policy.json")).expect("development policy");
    if policy.guests.max == development.guests.max
        && policy.actions.len() == development.actions.len()
        && development.actions.iter().all(|name| policy.allows(name))
    {
        "Development"
    } else {
        "Custom"
    }
}

fn is_bench_policy(policy: &crate::policy::Policy) -> bool {
    let mut actions = policy.actions.clone();
    actions.sort();
    let mut expected = vec![
        "capacity.read",
        "dir.list",
        "dir.pwd",
        "disk.read",
        "file.read",
        "file.stat",
        "file.write",
        "health.read",
        "self.read",
        "skill.list",
        "skill.read",
        "time.read",
    ];
    expected.sort();
    actions == expected && policy.guests.max == 0
}

fn read_body(request: &mut Request) -> Result<String, String> {
    if let Some(declared) = request.body_length() {
        if declared > BODY_LIMIT {
            return Err("request body too large".into());
        }
    }
    let mut bytes = Vec::new();
    let started = std::time::Instant::now();
    let mut reader = request.as_reader().take((BODY_LIMIT as u64) + 1);
    let mut chunk = [0u8; 4096];
    loop {
        if started.elapsed() > std::time::Duration::from_secs(8) {
            return Err("request body timed out".into());
        }
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => bytes.extend_from_slice(&chunk[..n]),
            Err(_) => return Err("request body is unreadable".into()),
        }
        if bytes.len() > BODY_LIMIT {
            break;
        }
    }
    if bytes.len() > BODY_LIMIT {
        return Err("request body too large".into());
    }
    if let Some(declared) = request.body_length() {
        if bytes.len() < declared {
            return Err("request body is incomplete".into());
        }
    }
    String::from_utf8(bytes).map_err(|_| "request body is not valid UTF-8".into())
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
