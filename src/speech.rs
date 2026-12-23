use crate::state::Home;
use std::fs;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub fn stub_path(home: &Home) -> std::path::PathBuf {
    home.root.join("speech.stub")
}

pub fn speak(home: &Home, text: Option<&str>) -> Result<String, String> {
    let message = text.unwrap_or("").trim();
    if message.is_empty() {
        return Err("speech text is required".into());
    }
    if stub_path(home).exists() {
        fs::write(home.mind_dir().join("spoken.txt"), message).map_err(|err| err.to_string())?;
        return Ok(format!("spoke {message}"));
    }
    if cfg!(target_os = "macos") && which("say") {
        run(Command::new("say").arg(message))?;
        return Ok(format!("spoke {message}"));
    }
    if which("espeak-ng") {
        run(Command::new("espeak-ng").arg(message))?;
        return Ok(format!("spoke {message}"));
    }
    if which("espeak") {
        run(Command::new("espeak").arg(message))?;
        return Ok(format!("spoke {message}"));
    }
    Err("no speech engine is available".into())
}

pub fn listen(home: &Home) -> Result<String, String> {
    if stub_path(home).exists() {
        let heard =
            fs::read_to_string(stub_path(home)).unwrap_or_else(|_| "stub heard speech".into());
        return Ok(heard.trim().to_string());
    }
    let wav = home.workspace_dir().join("speech").join("listen.wav");
    if let Some(parent) = wav.parent() {
        fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    if which("ffmpeg") {
        let input = if cfg!(target_os = "macos") {
            "none:0"
        } else {
            "default"
        };
        let format = if cfg!(target_os = "macos") {
            "avfoundation"
        } else {
            "alsa"
        };
        let mut child = Command::new("ffmpeg")
            .args(["-y", "-f", format, "-i", input, "-t", "4"])
            .arg(&wav)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| err.to_string())?;
        let started = Instant::now();
        let status = loop {
            if started.elapsed() > Duration::from_secs(12) {
                let _ = child.kill();
                let _ = child.wait();
                return Err("could not record speech".into());
            }
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => std::thread::sleep(Duration::from_millis(40)),
                Err(err) => return Err(err.to_string()),
            }
        };
        if !status.success() {
            return Err("could not record speech".into());
        }
    } else {
        return Err("no recorder is available".into());
    }
    if let Some(heard) = recognize(&wav) {
        return Ok(heard);
    }
    Ok(format!(
        "recorded {}. No speech recognizer is installed, so the recording was saved.",
        wav.strip_prefix(home.workspace_dir())
            .unwrap_or(&wav)
            .display()
    ))
}

fn recognize(wav: &std::path::Path) -> Option<String> {
    for bin in ["whisper", "whisper-cli", "whisper-cpp"] {
        if !which(bin) {
            continue;
        }
        let mut command = Command::new(bin);
        if bin == "whisper-cli" || bin == "whisper-cpp" {
            let model = whisper_model()?;
            command.args(["-m", &model, "-f", wav.to_str().unwrap_or(""), "-nt"]);
        } else {
            command.arg(wav);
        }
        let output = command.stdin(Stdio::null()).output().ok()?;
        let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if output.status.success() && !text.is_empty() {
            return Some(clean_whisper(&text));
        }
    }
    if which("python3") {
        let output = Command::new("python3")
            .args([
                "-m",
                "whisper",
                wav.to_str().unwrap_or(""),
                "--model",
                "tiny",
            ])
            .stdin(Stdio::null())
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if output.status.success() && !text.is_empty() {
            return Some(text);
        }
    }
    None
}

fn whisper_model() -> Option<String> {
    if let Ok(path) = std::env::var("USELESS_WHISPER_MODEL") {
        if std::path::Path::new(&path).is_file() {
            return Some(path);
        }
    }
    for path in [
        "/opt/homebrew/share/whisper.cpp/ggml-tiny.bin",
        "/usr/local/share/whisper.cpp/ggml-tiny.bin",
        "/usr/share/whisper.cpp/ggml-tiny.bin",
        "models/ggml-tiny.bin",
    ] {
        if std::path::Path::new(path).is_file() {
            return Some(path.to_string());
        }
    }
    None
}

fn clean_whisper(text: &str) -> String {
    text.lines()
        .map(|line| {
            let line = line.trim();
            if let Some((_, rest)) = line.split_once(']') {
                rest.trim()
            } else {
                line
            }
        })
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn which(name: &str) -> bool {
    Command::new("sh")
        .args(["-c", &format!("command -v {name} >/dev/null 2>&1")])
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn run(command: &mut Command) -> Result<(), String> {
    let status = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .status()
        .map_err(|err| err.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err("speech playback failed".into())
    }
}
