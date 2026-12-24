use crate::mind;
use crate::runtime::{Runtime, RuntimeError};
use crate::state::Home;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const TURN_TIMEOUT: Duration = Duration::from_secs(900);
const MODEL_WAIT: Duration = Duration::from_secs(900);
const PING_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Default, Serialize, Deserialize)]
struct Request {
    op: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    rights: String,
    #[serde(default)]
    caller: String,
    #[serde(default)]
    channel: String,
    #[serde(default)]
    origin: String,
    #[serde(default)]
    actor: String,
    #[serde(default)]
    request_id: String,
    #[serde(default)]
    task_id: String,
    #[serde(default)]
    session_id: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct Reply {
    ok: bool,
    #[serde(default)]
    reply: String,
    #[serde(default)]
    error: String,
    #[serde(default)]
    turns: Vec<String>,
    #[serde(default)]
    busy: bool,
    #[serde(default)]
    events: Vec<crate::events::DeviceEvent>,
}

struct OwnerState {
    runtime: Runtime,
    busy: bool,
}

pub fn run(runtime: Runtime) -> Result<String, RuntimeError> {
    if !runtime.home.is_booted() {
        return Err(RuntimeError::State(crate::state::StateError::NotBooted));
    }
    runtime.home.ensure_layout()?;
    crate::secret::use_surface();
    if owner_alive(&runtime.home) {
        return Err(RuntimeError::Message("owner is already running".into()));
    }
    clear_stale(&runtime.home);
    let sock = runtime.home.owner_sock_path();
    if sock.as_os_str().len() > 103 {
        return Err(RuntimeError::Message(
            "owner socket path is too long".into(),
        ));
    }
    if sock.exists() {
        let _ = fs::remove_file(&sock);
    }
    let listener =
        UnixListener::bind(&sock).map_err(|err| RuntimeError::Message(err.to_string()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&sock, fs::Permissions::from_mode(0o600));
    }
    fs::write(
        runtime.home.owner_pid_path(),
        format!("{}\n", std::process::id()),
    )?;
    fs::write(runtime.home.owner_port_path(), "unix\n")?;
    println!("owner unix:{}", sock.display());

    let driver = runtime
        .current_bundle()
        .map(|bundle| bundle.llm.driver)
        .unwrap_or_else(|_| "stub".into());
    crate::model::mark_start(&runtime.home, &driver);
    let setup = runtime.clone();
    thread::spawn(move || {
        let started = crate::model::spawn_owned(&setup.home, &setup);
        crate::model::after_start(&setup.home, &driver, started);
        let _ = crate::gate::revive_guests(&setup.home);
        crate::events::watch(setup.home.clone());
        let _ = crate::capacity::remember(&setup.home);
        let _ = crate::crypt::boot_unlock(&setup.home);
        let _ = crate::patrol::tick(&setup.home);
        let _ = setup.execute("self.read", None, None);
    });

    let home = runtime.home.clone();
    let state = Arc::new(Mutex::new(OwnerState {
        runtime,
        busy: false,
    }));
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        if !peer_allowed(&home, &stream) {
            continue;
        }
        let state = Arc::clone(&state);
        thread::spawn(move || {
            let _ = handle(state, stream);
        });
    }
    Ok("owner closed".into())
}

pub fn ensure(runtime: &Runtime) -> Result<(), RuntimeError> {
    if !runtime.home.is_booted() {
        return Err(RuntimeError::State(crate::state::StateError::NotBooted));
    }
    if ping(&runtime.home) {
        return Ok(());
    }
    let lock = runtime.home.mind_dir().join("owner.lock");
    let owned = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&lock)
        .is_ok();
    if owned {
        clear_stale_socket(&runtime.home);
        let exe =
            crate::gate::body_binary().map_err(|err| RuntimeError::Message(err.to_string()))?;
        Command::new(exe)
            .arg("--home")
            .arg(&runtime.home.root)
            .arg("owner")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::from(
                fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(runtime.home.mind_dir().join("owner.log"))?,
            ))
            .spawn()?;
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(90) {
        if ping(&runtime.home) {
            let _ = fs::remove_file(&lock);
            return Ok(());
        }
        thread::sleep(Duration::from_millis(50));
    }
    if owned {
        let _ = fs::remove_file(&lock);
    }
    Err(RuntimeError::Message("owner did not start".into()))
}

pub fn turn(runtime: &Runtime, text: &str) -> Result<String, RuntimeError> {
    turn_with(
        runtime,
        text,
        "",
        None,
        "owner_chat",
        "operator",
        (None, None),
    )
}

pub fn turn_remote(
    runtime: &Runtime,
    text: &str,
    caller: Option<String>,
) -> Result<String, RuntimeError> {
    let channel = crate::caller::current_channel();
    let origin = if channel == "acp" { "acp" } else { "a2a" };
    let actor = match &caller {
        Some(name) => format!("named:{name}"),
        None => "operator".into(),
    };
    turn_with(
        runtime,
        text,
        "remote",
        caller,
        origin,
        &actor,
        (None, None),
    )
}

pub fn turn_remote_ids(
    runtime: &Runtime,
    text: &str,
    caller: Option<String>,
    task_id: Option<String>,
    session_id: Option<String>,
) -> Result<String, RuntimeError> {
    let channel = crate::caller::current_channel();
    let origin = if channel == "acp" { "acp" } else { "a2a" };
    let actor = match &caller {
        Some(name) => format!("named:{name}"),
        None => "operator".into(),
    };
    turn_with(
        runtime,
        text,
        "remote",
        caller,
        origin,
        &actor,
        (task_id, session_id),
    )
}

fn turn_with(
    runtime: &Runtime,
    text: &str,
    rights: &str,
    caller: Option<String>,
    origin: &str,
    actor: &str,
    ids: (Option<String>, Option<String>),
) -> Result<String, RuntimeError> {
    let (task_id, session_id) = ids;
    ensure(runtime)?;
    let reply = call(
        &runtime.home,
        Request {
            op: "turn".into(),
            text: text.into(),
            rights: rights.into(),
            caller: caller.unwrap_or_default(),
            channel: crate::caller::current_channel(),
            origin: origin.into(),
            actor: actor.into(),
            request_id: crate::caller::new_id("req"),
            task_id: task_id.unwrap_or_default(),
            session_id: session_id.unwrap_or_default(),
        },
    )?;
    if reply.ok {
        Ok(reply.reply)
    } else {
        Err(RuntimeError::Message(reply.error))
    }
}

pub fn history(runtime: &Runtime) -> Result<Vec<String>, RuntimeError> {
    if !ping(&runtime.home) {
        return mind::load_history(&runtime.home).map_err(RuntimeError::from);
    }
    let reply = call(
        &runtime.home,
        Request {
            op: "history".into(),
            text: String::new(),
            ..Request::default()
        },
    )?;
    if reply.ok {
        Ok(reply.turns)
    } else {
        Err(RuntimeError::Message(reply.error))
    }
}

pub fn busy(runtime: &Runtime) -> bool {
    runtime.home.owner_busy_path().exists()
}

pub fn events(
    runtime: &Runtime,
    after: u64,
) -> Result<Vec<crate::events::DeviceEvent>, RuntimeError> {
    ensure(runtime)?;
    let reply = call(
        &runtime.home,
        Request {
            op: "events".into(),
            text: after.to_string(),
            ..Request::default()
        },
    )?;
    if reply.ok {
        Ok(reply.events)
    } else {
        Err(RuntimeError::Message(reply.error))
    }
}

pub fn stop(home: &Home) {
    if ping(home) {
        let _ = call(
            home,
            Request {
                op: "stop".into(),
                text: String::new(),
                ..Request::default()
            },
        );
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(2) && ping(home) {
            thread::sleep(Duration::from_millis(20));
        }
    }
    crate::model::shutdown(home);
    let _ = fs::remove_file(home.owner_pid_path());
    let _ = fs::remove_file(home.owner_port_path());
    let _ = fs::remove_file(home.owner_sock_path());
    let _ = fs::remove_file(home.owner_busy_path());
    let _ = fs::remove_file(home.mind_dir().join("owner.lock"));
}

fn clear_stale_socket(home: &Home) {
    if ping(home) {
        return;
    }
    let sock = home.owner_sock_path();
    if sock.exists() {
        let _ = fs::remove_file(&sock);
    }
}

fn handle(state: Arc<Mutex<OwnerState>>, mut stream: UnixStream) -> Result<(), RuntimeError> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let request: Request =
        serde_json::from_str(line.trim()).map_err(|err| RuntimeError::Message(err.to_string()))?;
    let reply = match request.op.as_str() {
        "ping" => Reply {
            ok: true,
            reply: "pong".into(),
            error: String::new(),
            turns: Vec::new(),
            busy: state.lock().unwrap().busy,
            events: Vec::new(),
        },
        "history" => {
            let runtime = state.lock().unwrap().runtime.clone();
            Reply {
                ok: true,
                reply: String::new(),
                error: String::new(),
                turns: mind::load_history(&runtime.home)?,
                busy: state.lock().unwrap().busy,
                events: Vec::new(),
            }
        }
        "events" => {
            let runtime = state.lock().unwrap().runtime.clone();
            let after = request.text.trim().parse::<u64>().unwrap_or(0);
            let _ = crate::events::scan_and_record(&runtime.home);
            Reply {
                ok: true,
                reply: String::new(),
                error: String::new(),
                turns: Vec::new(),
                busy: state.lock().unwrap().busy,
                events: crate::events::events_after(&runtime.home, after)?,
            }
        }
        "status" => {
            let busy = state.lock().unwrap().busy;
            Reply {
                ok: true,
                reply: if busy { "busy".into() } else { "ready".into() },
                error: String::new(),
                turns: Vec::new(),
                busy,
                events: Vec::new(),
            }
        }
        "turn" => run_turn(&state, &request),
        "stop" => {
            let reply = Reply {
                ok: true,
                reply: "stopping".into(),
                error: String::new(),
                turns: Vec::new(),
                busy: false,
                events: Vec::new(),
            };
            writeln!(stream, "{}", serde_json::to_string(&reply)?)?;
            std::process::exit(0);
        }
        other => Reply {
            ok: false,
            reply: String::new(),
            error: format!("unknown owner op {other}"),
            turns: Vec::new(),
            busy: false,
            events: Vec::new(),
        },
    };
    writeln!(stream, "{}", serde_json::to_string(&reply)?)?;
    Ok(())
}

fn run_turn(state: &Arc<Mutex<OwnerState>>, request: &Request) -> Reply {
    let text = request.text.trim();
    let rights = request.rights.trim();
    let caller = request.caller.trim();
    let channel = request.channel.trim();
    if text.is_empty() {
        return fail("user prompt is required");
    }
    let origin = match crate::context::parse_origin(if request.origin.trim().is_empty() {
        if rights == "remote" {
            if channel == "acp" {
                "acp"
            } else {
                "a2a"
            }
        } else {
            "owner_chat"
        }
    } else {
        request.origin.trim()
    }) {
        Ok(origin) => origin,
        Err(err) => return fail(&err),
    };
    if matches!(
        origin,
        crate::context::Origin::Direct
            | crate::context::Origin::System
            | crate::context::Origin::A2c
    ) {
        return fail("unknown origin");
    }
    let actor = if request.actor.starts_with("named:") {
        crate::context::Actor::Named(request.actor.trim_start_matches("named:").to_string())
    } else if !caller.is_empty() {
        crate::context::Actor::Named(caller.to_string())
    } else if origin == crate::context::Origin::Guest {
        crate::context::Actor::Guest("guest".into())
    } else {
        crate::context::Actor::Operator
    };
    let mut context = crate::context::RequestContext::new(origin, actor)
        .with_ids(nonempty(&request.task_id), nonempty(&request.session_id));
    if !request.request_id.trim().is_empty() {
        context.request_id = request.request_id.trim().to_string();
    }
    let deadline = Instant::now() + turn_timeout_for(&state.lock().unwrap().runtime.home);
    loop {
        {
            let mut guard = state.lock().unwrap();
            if !guard.busy {
                guard.busy = true;
                let _ = fs::write(guard.runtime.home.owner_busy_path(), b"busy\n");
                break;
            }
        }
        if Instant::now() > deadline {
            return fail("the mind is already answering");
        }
        thread::sleep(Duration::from_millis(40));
    }
    let _busy = BusyGuard {
        state: Arc::clone(state),
    };

    let runtime = state.lock().unwrap().runtime.for_request(context.clone());
    let _ = fs::write(
        runtime.home.mind_dir().join("last_turn.json"),
        serde_json::to_string(&runtime.context).unwrap_or_else(|_| "{}".into()),
    );
    let caller_name = if caller.is_empty() {
        None
    } else {
        Some(caller.to_string())
    };
    let channel_name = if channel.is_empty() {
        None
    } else {
        Some(channel.to_string())
    };
    let session = runtime
        .context
        .session_id
        .clone()
        .or_else(|| runtime.context.task_id.clone());
    let request_id = runtime.context.request_id.clone();
    let result = crate::caller::with_deadline(Some(deadline), || {
        crate::caller::with_request(Some(request_id), || {
            crate::caller::with_channel(channel_name, || {
                crate::caller::with_caller(caller_name, || {
                    crate::caller::with_session(session, || {
                        wait_for_model(&runtime.home)?;
                        if let Some(ms) = turn_sleep_ms(&runtime.home) {
                            thread::sleep(Duration::from_millis(ms));
                        }
                        if Instant::now() > deadline {
                            return Err(RuntimeError::Message("the turn deadline expired".into()));
                        }
                        let history = mind::working_set(&mind::load_history(&runtime.home)?);
                        let reply = runtime.turn(text, &history)?;
                        mind::append_turn(&runtime.home, text, &reply)?;
                        let _ = runtime.execute("self.read", None, None);
                        Ok::<String, RuntimeError>(reply)
                    })
                })
            })
        })
    });

    match result {
        Ok(reply) => Reply {
            ok: true,
            reply,
            error: String::new(),
            turns: Vec::new(),
            busy: false,
            events: Vec::new(),
        },
        Err(err) => fail(&err.to_string()),
    }
}

struct BusyGuard {
    state: Arc<Mutex<OwnerState>>,
}

impl Drop for BusyGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.state.lock() {
            guard.busy = false;
            let _ = fs::remove_file(guard.runtime.home.owner_busy_path());
        }
    }
}

fn turn_timeout() -> Duration {
    std::env::var("USELESS_TURN_DEADLINE_MS")
        .ok()
        .and_then(|raw| raw.parse::<u64>().ok())
        .map(Duration::from_millis)
        .unwrap_or(TURN_TIMEOUT)
}

fn turn_timeout_for(home: &Home) -> Duration {
    home.fault_text("turn.deadline")
        .and_then(|raw| raw.parse::<u64>().ok())
        .map(Duration::from_millis)
        .unwrap_or_else(turn_timeout)
}

fn turn_sleep_ms(home: &Home) -> Option<u64> {
    home.fault_text("turn.sleep")
        .and_then(|raw| raw.parse::<u64>().ok())
        .or_else(|| {
            std::env::var("USELESS_TURN_SLEEP_MS")
                .ok()
                .and_then(|raw| raw.parse::<u64>().ok())
        })
}

fn nonempty(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

fn fail(error: &str) -> Reply {
    Reply {
        ok: false,
        reply: String::new(),
        error: error.into(),
        turns: Vec::new(),
        busy: false,
        events: Vec::new(),
    }
}

fn ping(home: &Home) -> bool {
    call_with_timeout(
        home,
        Request {
            op: "ping".into(),
            text: String::new(),
            ..Request::default()
        },
        PING_TIMEOUT,
    )
    .map(|reply| reply.ok)
    .unwrap_or(false)
}

fn call(home: &Home, request: Request) -> Result<Reply, RuntimeError> {
    call_with_timeout(home, request, TURN_TIMEOUT)
}

fn call_with_timeout(
    home: &Home,
    request: Request,
    timeout: Duration,
) -> Result<Reply, RuntimeError> {
    let sock = home.owner_sock_path();
    let mut stream = UnixStream::connect(&sock)
        .map_err(|_| RuntimeError::Message("owner is not running".into()))?;
    stream.set_read_timeout(Some(timeout)).ok();
    stream.set_write_timeout(Some(Duration::from_secs(10))).ok();
    writeln!(stream, "{}", serde_json::to_string(&request)?)?;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).map_err(|err| {
        if matches!(
            err.kind(),
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
        ) {
            RuntimeError::Message("the mind timed out".into())
        } else {
            RuntimeError::Message(err.to_string())
        }
    })?;
    serde_json::from_str(line.trim()).map_err(|err| RuntimeError::Message(err.to_string()))
}

fn model_ready_path(home: &Home) -> std::path::PathBuf {
    home.mind_dir().join("model.ready")
}

fn wait_for_model(home: &Home) -> Result<(), RuntimeError> {
    crate::model::wait_ready(home, MODEL_WAIT)
        .map(|_| ())
        .map_err(RuntimeError::Message)
}

fn owner_alive(home: &Home) -> bool {
    ping(home)
}

fn peer_allowed(home: &Home, stream: &UnixStream) -> bool {
    if home.fault("owner.deny") || std::env::var_os("USELESS_OWNER_DENY_PEER").is_some() {
        return false;
    }
    peer_uid(stream)
        .map(|uid| uid == unsafe { libc::geteuid() })
        .unwrap_or(false)
}

fn peer_uid(stream: &UnixStream) -> Option<u32> {
    use std::os::unix::io::AsRawFd;
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        let mut uid = 0;
        let mut gid = 0;
        let rc = unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) };
        if rc == 0 {
            Some(uid)
        } else {
            None
        }
    }
    #[cfg(target_os = "linux")]
    {
        let mut cred = libc::ucred {
            pid: 0,
            uid: 0,
            gid: 0,
        };
        let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        let rc = unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                &mut cred as *mut _ as *mut _,
                &mut len,
            )
        };
        if rc == 0 {
            Some(cred.uid)
        } else {
            None
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "linux")))]
    {
        let _ = stream;
        Some(unsafe { libc::geteuid() })
    }
}

fn clear_stale(home: &Home) {
    if let Ok(raw) = fs::read_to_string(home.owner_pid_path()) {
        if let Ok(pid) = raw.trim().parse::<i32>() {
            if unsafe { libc::kill(pid, 0) } != 0 {
                let _ = fs::remove_file(home.owner_pid_path());
                let _ = fs::remove_file(home.owner_port_path());
                let _ = fs::remove_file(home.owner_sock_path());
                let _ = fs::remove_file(home.owner_busy_path());
                let _ = fs::remove_file(model_ready_path(home));
            }
        }
    }
    if let Ok(raw) = fs::read_to_string(home.model_lock_path()) {
        if let Ok(pid) = raw.trim().parse::<i32>() {
            if unsafe { libc::kill(pid, 0) } != 0 {
                let _ = fs::remove_file(home.model_lock_path());
            }
        } else {
            let _ = fs::remove_file(home.model_lock_path());
        }
    }
}
