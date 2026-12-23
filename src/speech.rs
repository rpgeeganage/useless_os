use crate::state::Home;
use std::fs;
use std::process::{Command, Stdio};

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
        let status = Command::new("ffmpeg")
            .args(["-y", "-f", format, "-i", input, "-t", "4"])
            .arg(&wav)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|err| err.to_string())?;
        if !status.success() {
            return Err("could not record speech".into());
        }
    } else {
        return Err("no recorder is available".into());
    }
    if which("whisper") {
        let output = Command::new("whisper")
            .arg(&wav)
            .args(["--model", "tiny", "--output_format", "txt"])
            .stdin(Stdio::null())
            .output()
            .map_err(|err| err.to_string())?;
        if output.status.success() {
            return Ok(String::from_utf8_lossy(&output.stdout).trim().to_string());
        }
    }
    Ok(format!(
        "recorded {}. No speech recognizer is installed, so the recording was saved.",
        wav.strip_prefix(home.workspace_dir())
            .unwrap_or(&wav)
            .display()
    ))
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
