use crate::mind;
use crate::runtime::{Runtime, RuntimeError};
use crate::state::Home;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const TURN_TIMEOUT: Duration = Duration::from_secs(300);

#[derive(Debug, Serialize, Deserialize)]
struct Request {
    op: String,
    #[serde(default)]
    text: String,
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
    runtime.current_bundle()?;
    runtime.home.ensure_layout()?;
    if owner_alive(&runtime.home) {
        return Err(RuntimeError::Message("owner is already running".into()));
    }
    clear_stale(&runtime.home);

    let listener =
        TcpListener::bind("127.0.0.1:0").map_err(|err| RuntimeError::Message(err.to_string()))?;
    let port = listener
        .local_addr()
        .map_err(|err| RuntimeError::Message(err.to_string()))?
        .port();
    fs::write(
        runtime.home.owner_pid_path(),
        format!("{}\n", std::process::id()),
    )?;
    fs::write(runtime.home.owner_port_path(), format!("{port}\n"))?;
    println!("owner 127.0.0.1:{port}");

    if let Err(err) = crate::llm::start_resident_model(&runtime) {
        let _ = fs::write(
            runtime.home.mind_dir().join("owner.log"),
            format!("resident model: {err}\n"),
        );
    }
    crate::gate::revive_guests(&runtime.home).map_err(RuntimeError::from)?;
    crate::events::watch(runtime.home.clone());
    let _ = crate::capacity::remember(&runtime.home);
    let _ = crate::crypt::boot_unlock(&runtime.home);
    let _ = crate::patrol::tick(&runtime.home);
    let _ = runtime.execute("self.read", None, None);

    let state = Arc::new(Mutex::new(OwnerState {
        runtime,
        busy: false,
    }));
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let state = Arc::clone(&state);
        thread::spawn(move || {
            let _ = handle(state, stream);
        });
    }
    Ok("owner closed".into())
}

pub fn ensure(runtime: &Runtime) -> Result<(), RuntimeError> {
    runtime.current_bundle()?;
    if ping(&runtime.home) {
        return Ok(());
    }
    let exe = crate::gate::body_binary().map_err(|err| RuntimeError::Message(err.to_string()))?;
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
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(90) {
        if ping(&runtime.home) {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(50));
    }
    Err(RuntimeError::Message("owner did not start".into()))
}

pub fn turn(runtime: &Runtime, text: &str) -> Result<String, RuntimeError> {
    ensure(runtime)?;
    let reply = call(
        &runtime.home,
        Request {
            op: "turn".into(),
            text: text.into(),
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
        },
    )?;
    if reply.ok {
        Ok(reply.events)
    } else {
        Err(RuntimeError::Message(reply.error))
    }
}

pub fn stop(home: &Home) {
    if let Ok(raw) = fs::read_to_string(home.owner_pid_path()) {
        if let Ok(pid) = raw.trim().parse::<i32>() {
            unsafe {
                libc::kill(pid, libc::SIGTERM);
            }
        }
    }
    crate::llm::stop_resident_model(home);
    let _ = fs::remove_file(home.owner_pid_path());
    let _ = fs::remove_file(home.owner_port_path());
    let _ = fs::remove_file(home.owner_busy_path());
}

fn handle(state: Arc<Mutex<OwnerState>>, mut stream: TcpStream) -> Result<(), RuntimeError> {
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
        "turn" => run_turn(&state, request.text.trim()),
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

fn run_turn(state: &Arc<Mutex<OwnerState>>, text: &str) -> Reply {
    if text.is_empty() {
        return fail("user prompt is required");
    }
    let start = Instant::now();
    loop {
        {
            let mut guard = state.lock().unwrap();
            if !guard.busy {
                guard.busy = true;
                let _ = fs::write(guard.runtime.home.owner_busy_path(), b"busy\n");
                break;
            }
        }
        if start.elapsed() > TURN_TIMEOUT {
            return fail("the mind is already answering");
        }
        thread::sleep(Duration::from_millis(40));
    }

    let runtime = state.lock().unwrap().runtime.clone();
    let result = (|| {
        let history = mind::working_set(&mind::load_history(&runtime.home)?);
        let reply = runtime.turn(text, &history)?;
        mind::append_turn(&runtime.home, text, &reply)?;
        let _ = runtime.execute("self.read", None, None);
        Ok::<String, RuntimeError>(reply)
    })();

    {
        let mut guard = state.lock().unwrap();
        guard.busy = false;
        let _ = fs::remove_file(guard.runtime.home.owner_busy_path());
    }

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
    call(
        home,
        Request {
            op: "ping".into(),
            text: String::new(),
        },
    )
    .map(|reply| reply.ok)
    .unwrap_or(false)
}

fn call(home: &Home, request: Request) -> Result<Reply, RuntimeError> {
    let port = fs::read_to_string(home.owner_port_path())
        .map_err(|_| RuntimeError::Message("owner is not running".into()))?;
    let port = port.trim();
    let mut stream = TcpStream::connect(format!("127.0.0.1:{port}"))
        .map_err(|_| RuntimeError::Message("owner is not running".into()))?;
    stream.set_read_timeout(Some(TURN_TIMEOUT)).ok();
    stream.set_write_timeout(Some(Duration::from_secs(10))).ok();
    writeln!(stream, "{}", serde_json::to_string(&request)?)?;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    serde_json::from_str(line.trim()).map_err(|err| RuntimeError::Message(err.to_string()))
}

fn owner_alive(home: &Home) -> bool {
    ping(home)
}

fn clear_stale(home: &Home) {
    if let Ok(raw) = fs::read_to_string(home.owner_pid_path()) {
        if let Ok(pid) = raw.trim().parse::<i32>() {
            if unsafe { libc::kill(pid, 0) } != 0 {
                let _ = fs::remove_file(home.owner_pid_path());
                let _ = fs::remove_file(home.owner_port_path());
                let _ = fs::remove_file(home.owner_busy_path());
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
