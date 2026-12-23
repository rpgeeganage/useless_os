use crate::policy::Policy;
use crate::state::Home;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static BROWSE_LOCK: Mutex<()> = Mutex::new(());
static BROWSE_SHOT: Mutex<Option<(String, Instant)>> = Mutex::new(None);

const STUB_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

const STUB_JPEG: &[u8] = &[
    0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00, 0x01,
    0x00, 0x01, 0x00, 0x00, 0xFF, 0xDB, 0x00, 0x43, 0x00, 0x08, 0x06, 0x06, 0x07, 0x06, 0x05, 0x08,
    0x07, 0x07, 0x07, 0x09, 0x09, 0x08, 0x0A, 0x0C, 0x14, 0x0D, 0x0C, 0x0B, 0x0B, 0x0C, 0x19, 0x12,
    0x13, 0x0F, 0x14, 0x1D, 0x1A, 0x1F, 0x1E, 0x1D, 0x1A, 0x1C, 0x1C, 0x20, 0x24, 0x2E, 0x27, 0x20,
    0x22, 0x2C, 0x23, 0x1C, 0x1C, 0x28, 0x37, 0x29, 0x2C, 0x30, 0x31, 0x34, 0x34, 0x34, 0x1F, 0x27,
    0x39, 0x3D, 0x38, 0x32, 0x3C, 0x2E, 0x33, 0x34, 0x32, 0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x00, 0x01,
    0x00, 0x01, 0x01, 0x01, 0x11, 0x00, 0xFF, 0xC4, 0x00, 0x14, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x08, 0xFF, 0xC4, 0x00, 0x14,
    0x10, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3F, 0x00, 0x7F, 0xFF, 0xD9,
];

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct View {
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Camera {
    pub name: String,
    pub path: String,
}

pub fn view_path(home: &Home) -> PathBuf {
    home.mind_dir().join("view.json")
}

pub fn camera_stub_path(home: &Home) -> PathBuf {
    home.root.join("camera.stub")
}

pub fn load_view(home: &Home) -> View {
    fs::read(view_path(home))
        .ok()
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .unwrap_or_default()
}

pub fn save_view(home: &Home, view: &View) -> Result<(), String> {
    home.ensure_layout().map_err(|err| err.to_string())?;
    fs::write(
        view_path(home),
        serde_json::to_vec_pretty(view).map_err(|err| err.to_string())?,
    )
    .map_err(|err| err.to_string())
}

pub fn cookie_jar(home: &Home) -> PathBuf {
    home.mind_dir().join("cookies.txt")
}

pub fn browse_open(home: &Home, policy: &Policy, target: Option<&str>) -> Result<String, String> {
    let mut page = fetch_page(home, policy, target)?;
    page.saved = save_browse_note(home, &page)?;
    let view = View {
        kind: "browse".into(),
        title: page.title.clone(),
        url: page.url.clone(),
        path: page.saved.clone(),
        text: page.text.clone(),
    };
    save_view(home, &view)?;
    if let Ok(frame) = render_page(home, policy, &page.url) {
        let mut shown = view;
        shown.path = frame;
        save_view(home, &shown)?;
    }
    serde_json::to_string_pretty(&page).map_err(|err| err.to_string())
}

pub fn open_in_browser(
    home: &Home,
    policy: &Policy,
    target: Option<&str>,
) -> Result<String, String> {
    let url = parse_url(target.unwrap_or(""))?;
    if !policy.allows_host(&url.host) {
        return Err(format!("host {} is not allowed", url.host));
    }
    let mut view = View {
        kind: "browse".into(),
        title: url.href.clone(),
        url: url.href.clone(),
        ..View::default()
    };
    if let Ok(page) = fetch_page(home, policy, Some(&url.href)) {
        view.title = page.title;
        view.text = page.text;
    }
    save_view(home, &view)?;
    match render_page(home, policy, &url.href) {
        Ok(frame) => {
            view.path = frame;
            save_view(home, &view)?;
        }
        Err(err) if view.text.is_empty() => return Err(err),
        Err(_) => {}
    }
    Ok(url.href)
}

pub fn browse_stub_path(home: &Home) -> PathBuf {
    home.root.join("browse.stub")
}

pub fn browse_live_rel() -> &'static str {
    "browse/live.png"
}

pub fn browse_frame(home: &Home, policy: &Policy) -> Result<Vec<u8>, String> {
    let view = load_view(home);
    if view.kind != "browse" || view.url.is_empty() {
        return Err("no page is open".into());
    }
    match render_page(home, policy, &view.url) {
        Ok(relative) => media_bytes(home, &relative),
        Err(err) => {
            let live = home.workspace_dir().join(browse_live_rel());
            if live.is_file() {
                media_bytes(home, browse_live_rel())
            } else {
                Err(err)
            }
        }
    }
}

pub fn browse_html(
    home: &Home,
    policy: &Policy,
    target: Option<&str>,
) -> Result<(String, String), String> {
    let url = parse_url(target.unwrap_or(""))?;
    if !policy.allows_host(&url.host) {
        return Err(format!("host {} is not allowed", url.host));
    }
    let body = fetch_bytes(home, &url.href, 2_097_152)?;
    let html = String::from_utf8_lossy(&body).to_string();
    let rewritten = rewrite_html(&html, &url.href);
    Ok((url.href, rewritten))
}

pub fn browse_view(home: &Home, policy: &Policy, target: Option<&str>) -> Result<String, String> {
    let (href, html) = browse_html(home, policy, target)?;
    let title = extract_title(&html).unwrap_or_else(|| href.clone());
    let path = render_page(home, policy, &href).unwrap_or_default();
    save_view(
        home,
        &View {
            kind: "browse".into(),
            title,
            url: href,
            path,
            ..View::default()
        },
    )?;
    Ok(html)
}

pub fn cam_list(home: &Home) -> Result<String, String> {
    serde_json::to_string_pretty(&list_cameras(home)).map_err(|err| err.to_string())
}

pub fn cam_snap(home: &Home, target: Option<&str>) -> Result<String, String> {
    let path = capture_camera(home, target)?;
    let view = View {
        kind: "image".into(),
        title: "Camera".into(),
        path: path.clone(),
        ..View::default()
    };
    save_view(home, &view)?;
    Ok(format!("saved {path}"))
}

pub fn cam_frame(home: &Home) -> Result<Vec<u8>, String> {
    let path = capture_live(home)?;
    save_view(
        home,
        &View {
            kind: "camera".into(),
            title: "Camera".into(),
            path: path.clone(),
            ..View::default()
        },
    )?;
    media_bytes(home, &path)
}

pub fn media_show(home: &Home, target: Option<&str>) -> Result<String, String> {
    let relative = target.ok_or_else(|| "path is required".to_string())?;
    let bytes = media_bytes(home, relative)?;
    if bytes.is_empty() {
        return Err("file is empty".into());
    }
    let view = View {
        kind: "image".into(),
        title: relative.into(),
        path: relative.into(),
        ..View::default()
    };
    save_view(home, &view)?;
    Ok(format!("showing {relative}"))
}

pub fn media_bytes(home: &Home, relative: &str) -> Result<Vec<u8>, String> {
    let path = workspace_file(home, relative)?;
    let kind = media_kind(&path)?;
    if kind.is_empty() {
        return Err("that file is not an image".into());
    }
    fs::read(path).map_err(|err| err.to_string())
}

pub fn media_kind(path: &Path) -> Result<String, String> {
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if name.ends_with(".jpg") || name.ends_with(".jpeg") {
        Ok("image/jpeg".into())
    } else if name.ends_with(".png") {
        Ok("image/png".into())
    } else if name.ends_with(".gif") {
        Ok("image/gif".into())
    } else if name.ends_with(".webp") {
        Ok("image/webp".into())
    } else {
        Ok(String::new())
    }
}

pub fn screen_snap(home: &Home) -> Result<String, String> {
    fs::create_dir_all(home.workspace_dir().join("screen")).map_err(|err| err.to_string())?;
    let relative = format!("screen/snap-{}.png", stamp());
    let dest = home.workspace_dir().join(&relative);
    if cfg!(target_os = "macos") {
        run_ok(Command::new("screencapture").args(["-x", dest.to_str().unwrap_or("")]))?;
    } else if Path::new("/usr/bin/ffmpeg").exists() || which("ffmpeg") {
        let display = std::env::var("DISPLAY").unwrap_or_else(|_| ":0".into());
        run_ok(Command::new("ffmpeg").args([
            "-y",
            "-f",
            "x11grab",
            "-i",
            &display,
            "-frames:v",
            "1",
            dest.to_str().unwrap_or(""),
        ]))?;
    } else {
        return Err("this machine has no screenshot tool".into());
    }
    if !dest.exists() {
        return Err("screenshot failed".into());
    }
    let view = View {
        kind: "image".into(),
        title: "Screen".into(),
        path: relative.clone(),
        ..View::default()
    };
    save_view(home, &view)?;
    Ok(format!("saved {relative}"))
}

pub fn audio_list() -> Result<String, String> {
    let mut devices = Vec::new();
    if cfg!(target_os = "macos") {
        if let Ok(output) = Command::new("system_profiler")
            .args(["SPAudioDataType", "-detailLevel", "mini"])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            for line in text.lines() {
                let line = line.trim();
                if line.ends_with(':') && !line.starts_with("Audio") && line.len() > 1 {
                    devices.push(line.trim_end_matches(':').to_string());
                }
            }
        }
    } else if let Ok(entries) = fs::read_dir("/dev/snd") {
        for entry in entries.flatten() {
            devices.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    devices.sort();
    devices.dedup();
    serde_json::to_string_pretty(&devices).map_err(|err| err.to_string())
}

pub fn audio_play(home: &Home, target: Option<&str>) -> Result<String, String> {
    let relative = target
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "sound file is required".to_string())?;
    let path = workspace_file(home, relative)?;
    if !path.is_file() {
        return Err("path is not a file".into());
    }
    if home.root.join("audio.stub").exists() {
        fs::write(home.mind_dir().join("played.txt"), relative).map_err(|err| err.to_string())?;
        return Ok(format!("played {relative}"));
    }
    if cfg!(target_os = "macos") && which("afplay") {
        run_ok(Command::new("afplay").arg(&path))?;
        return Ok(format!("played {relative}"));
    }
    if which("aplay") {
        run_ok(Command::new("aplay").arg(&path))?;
        return Ok(format!("played {relative}"));
    }
    if which("paplay") {
        run_ok(Command::new("paplay").arg(&path))?;
        return Ok(format!("played {relative}"));
    }
    if which("ffplay") {
        run_ok(
            Command::new("ffplay")
                .args(["-nodisp", "-autoexit"])
                .arg(&path),
        )?;
        return Ok(format!("played {relative}"));
    }
    Err("no sound player is available".into())
}

pub fn clip_read(home: &Home) -> Result<String, String> {
    let stub = home.root.join("clip.stub");
    if stub.exists() {
        return fs::read_to_string(stub).map_err(|err| err.to_string());
    }
    if cfg!(target_os = "macos") && which("pbpaste") {
        return command_text(Command::new("pbpaste"));
    }
    if which("wl-paste") {
        return command_text(Command::new("wl-paste"));
    }
    if which("xclip") {
        let mut command = Command::new("xclip");
        command.args(["-selection", "clipboard", "-o"]);
        return command_text(command);
    }
    if which("xsel") {
        let mut command = Command::new("xsel");
        command.args(["--clipboard", "--output"]);
        return command_text(command);
    }
    Err("no clipboard is available".into())
}

pub fn clip_write(home: &Home, text: Option<&str>) -> Result<String, String> {
    let value = text.unwrap_or("");
    if value.len() > 32_000 {
        return Err("clipboard text is too long".into());
    }
    let stub = home.root.join("clip.stub");
    if stub.exists() || home.root.join("audio.stub").exists() {
        fs::write(&stub, value).map_err(|err| err.to_string())?;
        return Ok("wrote the clipboard".into());
    }
    if cfg!(target_os = "macos") && which("pbcopy") {
        pipe_text(Command::new("pbcopy"), value)?;
        return Ok("wrote the clipboard".into());
    }
    if which("wl-copy") {
        pipe_text(Command::new("wl-copy"), value)?;
        return Ok("wrote the clipboard".into());
    }
    if which("xclip") {
        let mut command = Command::new("xclip");
        command.args(["-selection", "clipboard"]);
        pipe_text(command, value)?;
        return Ok("wrote the clipboard".into());
    }
    if which("xsel") {
        let mut command = Command::new("xsel");
        command.args(["--clipboard", "--input"]);
        pipe_text(command, value)?;
        return Ok("wrote the clipboard".into());
    }
    Err("no clipboard is available".into())
}

fn command_text(mut command: Command) -> Result<String, String> {
    let output = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|err| err.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

fn pipe_text(mut command: Command, text: &str) -> Result<(), String> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| err.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        use std::io::Write;
        stdin
            .write_all(text.as_bytes())
            .map_err(|err| err.to_string())?;
    }
    let output = child.wait_with_output().map_err(|err| err.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(())
}

pub fn list_files(home: &Home, target: Option<&str>) -> Result<String, String> {
    let relative = target.unwrap_or(".");
    let dir = if relative.is_empty() || relative == "." || relative == "/" || relative == "home" {
        home.workspace_dir()
    } else {
        workspace_file(home, relative)?
    };
    if !dir.is_dir() {
        return Err("path is not a folder".into());
    }
    let mut items = Vec::new();
    for entry in fs::read_dir(&dir).map_err(|err| err.to_string())? {
        let entry = entry.map_err(|err| err.to_string())?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let kind = if entry.path().is_dir() { "dir" } else { "file" };
        let size = entry.metadata().ok().map(|meta| meta.len()).unwrap_or(0);
        items.push(serde_json::json!({"name": name, "kind": kind, "size": size}));
    }
    items.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    serde_json::to_string(&items).map_err(|err| err.to_string())
}

fn list_cameras(home: &Home) -> Vec<Camera> {
    if camera_stub_path(home).exists() {
        return vec![Camera {
            name: "stub camera".into(),
            path: "stub".into(),
        }];
    }
    let mut cameras = Vec::new();
    if let Ok(entries) = fs::read_dir("/dev") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("video") {
                cameras.push(Camera {
                    name: name.clone(),
                    path: format!("/dev/{name}"),
                });
            }
        }
    }
    if cameras.is_empty() && cfg!(target_os = "macos") {
        cameras.extend(macos_cameras());
        if cameras.is_empty() {
            cameras.push(Camera {
                name: "default camera".into(),
                path: "0".into(),
            });
        }
    }
    cameras.sort_by(|a, b| a.name.cmp(&b.name));
    cameras
}

fn capture_live(home: &Home) -> Result<String, String> {
    fs::create_dir_all(home.workspace_dir().join("camera")).map_err(|err| err.to_string())?;
    let relative = "camera/live.jpg".to_string();
    capture_into(home, None, &relative)?;
    Ok(relative)
}

fn capture_camera(home: &Home, target: Option<&str>) -> Result<String, String> {
    fs::create_dir_all(home.workspace_dir().join("camera")).map_err(|err| err.to_string())?;
    let relative = format!("camera/snap-{}.jpg", stamp());
    capture_into(home, target, &relative)?;
    Ok(relative)
}

fn capture_into(home: &Home, target: Option<&str>, relative: &str) -> Result<(), String> {
    let dest = home.workspace_dir().join(relative);
    if camera_stub_path(home).exists() {
        fs::write(&dest, STUB_JPEG).map_err(|err| err.to_string())?;
        return Ok(());
    }
    let cameras = list_cameras(home);
    if cameras.is_empty() {
        return Err("no camera is attached".into());
    }
    let chosen: Vec<&Camera> = if let Some(name) = target {
        cameras
            .iter()
            .filter(|camera| camera.name == name || camera.path == name)
            .collect()
    } else {
        cameras.iter().collect()
    };
    if chosen.is_empty() {
        return Err("no camera is attached".into());
    }
    if which("ffmpeg") {
        if cfg!(target_os = "macos") {
            let mut last = "camera capture failed".to_string();
            for camera in chosen {
                match run_ok(Command::new("ffmpeg").args([
                    "-y",
                    "-f",
                    "avfoundation",
                    "-framerate",
                    "30",
                    "-pixel_format",
                    "uyvy422",
                    "-i",
                    &camera.path,
                    "-frames:v",
                    "1",
                    dest.to_str().unwrap_or(""),
                ])) {
                    Ok(()) if dest.exists() => return Ok(()),
                    Ok(()) => last = "camera capture failed".into(),
                    Err(err) => last = err,
                }
            }
            return Err(last);
        } else {
            run_ok(Command::new("ffmpeg").args([
                "-y",
                "-f",
                "v4l2",
                "-i",
                &chosen[0].path,
                "-frames:v",
                "1",
                dest.to_str().unwrap_or(""),
            ]))?;
        }
    } else if which("fswebcam") && !cfg!(target_os = "macos") {
        run_ok(Command::new("fswebcam").args([
            "-d",
            &chosen[0].path,
            "--no-banner",
            dest.to_str().unwrap_or(""),
        ]))?;
    } else {
        return Err("this machine has no camera capture tool".into());
    }
    if !dest.exists() {
        return Err("camera capture failed".into());
    }
    Ok(())
}

#[derive(Serialize)]
struct Page {
    url: String,
    title: String,
    text: String,
    links: Vec<String>,
    saved: String,
}

fn fetch_page(home: &Home, policy: &Policy, target: Option<&str>) -> Result<Page, String> {
    let url = parse_url(target.unwrap_or(""))?;
    if !policy.allows_host(&url.host) {
        return Err(format!("host {} is not allowed", url.host));
    }
    let body = fetch_bytes(home, &url.href, 1_048_576)?;
    let html = String::from_utf8_lossy(&body).to_string();
    let title = extract_title(&html).unwrap_or_else(|| url.host.clone());
    let text = extract_text(&html);
    let links = extract_links(&html, &url.href);
    Ok(Page {
        url: url.href,
        title,
        text,
        links,
        saved: String::new(),
    })
}

fn save_browse_note(home: &Home, page: &Page) -> Result<String, String> {
    fs::create_dir_all(home.workspace_dir().join("browse")).map_err(|err| err.to_string())?;
    let relative = format!("browse/page-{}.txt", stamp());
    let body = format!("{}\n{}\n\n{}\n", page.title, page.url, page.text);
    fs::write(home.workspace_dir().join(&relative), body).map_err(|err| err.to_string())?;
    Ok(relative)
}

struct FetchUrl {
    href: String,
    host: String,
}

fn parse_url(raw: &str) -> Result<FetchUrl, String> {
    let href = normalize_target(raw);
    let rest = href
        .strip_prefix("https://")
        .or_else(|| href.strip_prefix("http://"))
        .ok_or_else(|| "url must be http or https".to_string())?;
    let hostport = rest.split('/').next().unwrap_or("");
    let host = hostport.split('@').next_back().unwrap_or("");
    let host = host.split(':').next().unwrap_or("");
    if host.is_empty() || host.contains("..") {
        return Err("url host is invalid".into());
    }
    Ok(FetchUrl {
        host: host.to_string(),
        href,
    })
}

fn normalize_target(raw: &str) -> String {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    match lower.as_str() {
        "google" | "google.com" | "www.google.com" => "https://www.google.com".into(),
        "amazon" | "amazon.com" | "www.amazon.com" => "https://www.amazon.com".into(),
        "youtube" | "youtube.com" | "www.youtube.com" => "https://www.youtube.com".into(),
        "wikipedia" | "wikipedia.org" | "www.wikipedia.org" => "https://www.wikipedia.org".into(),
        "github" | "github.com" | "www.github.com" => "https://github.com".into(),
        _ if !trimmed.contains("://") && trimmed.contains('.') && !trimmed.contains(' ') => {
            format!("https://{trimmed}")
        }
        _ => trimmed.to_string(),
    }
}

fn fetch_bytes(home: &Home, url: &str, max: u32) -> Result<Vec<u8>, String> {
    let _ = fs::create_dir_all(home.mind_dir());
    let jar = cookie_jar(home);
    let output = Command::new("curl")
        .arg("-fsSL")
        .arg("--max-time")
        .arg("20")
        .arg("--max-filesize")
        .arg(max.to_string())
        .arg("-c")
        .arg(&jar)
        .arg("-b")
        .arg(&jar)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|err| err.to_string())?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(format!("fetch failed: {}", err.trim()));
    }
    let _ = crate::state::write_private(&jar, &fs::read_to_string(&jar).unwrap_or_default());
    Ok(output.stdout)
}

fn render_page(home: &Home, policy: &Policy, href: &str) -> Result<String, String> {
    let url = parse_url(href)?;
    if !policy.allows_host(&url.host) {
        return Err(format!("host {} is not allowed", url.host));
    }
    let _guard = BROWSE_LOCK
        .lock()
        .map_err(|_| "browse renderer is busy".to_string())?;
    fs::create_dir_all(home.workspace_dir().join("browse")).map_err(|err| err.to_string())?;
    let relative = browse_live_rel().to_string();
    let dest = home.workspace_dir().join(&relative);
    if dest.is_file() {
        if let Ok(shot) = BROWSE_SHOT.lock() {
            if let Some((href, at)) = shot.as_ref() {
                if href == &url.href && at.elapsed() < Duration::from_secs(8) {
                    return Ok(relative);
                }
            }
        }
    }
    if browse_stub_path(home).exists()
        || std::env::var("USELESS_BROWSE_LAUNCH").ok().as_deref() == Some("0")
    {
        fs::write(&dest, STUB_PNG).map_err(|err| err.to_string())?;
        remember_shot(&url.href);
        return Ok(relative);
    }
    let chrome = chrome_binary()
        .ok_or_else(|| "no device browser is available. Install Chromium or Chrome.".to_string())?;
    let profile = home.mind_dir().join("chrome");
    fs::create_dir_all(&profile).map_err(|err| err.to_string())?;
    let mut command = Command::new(chrome);
    command
        .arg("--headless=new")
        .arg("--disable-gpu")
        .arg("--hide-scrollbars")
        .arg("--no-first-run")
        .arg("--disable-extensions")
        .arg("--window-size=1280,900")
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg(format!("--screenshot={}", dest.display()))
        .arg("--virtual-time-budget=4000")
        .arg(&url.href);
    if chrome_no_sandbox() {
        command.arg("--no-sandbox");
    }
    run_ok_for(&mut command, Duration::from_secs(15))?;
    if !dest.is_file() {
        let fallback = std::env::current_dir()
            .ok()
            .map(|cwd| cwd.join("screenshot.png"))
            .filter(|path| path.is_file());
        if let Some(path) = fallback {
            fs::copy(&path, &dest).map_err(|err| err.to_string())?;
        }
    }
    if !dest.is_file() {
        return Err("the device browser did not capture the page".into());
    }
    remember_shot(&url.href);
    Ok(relative)
}

fn remember_shot(href: &str) {
    if let Ok(mut shot) = BROWSE_SHOT.lock() {
        *shot = Some((href.to_string(), Instant::now()));
    }
}

fn chrome_no_sandbox() -> bool {
    if Path::new("/.dockerenv").exists()
        || std::env::var("USELESS_CHROME_NO_SANDBOX").ok().as_deref() == Some("1")
    {
        return true;
    }
    Command::new("id")
        .arg("-u")
        .output()
        .ok()
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|value| value.trim() == "0")
        .unwrap_or(false)
}

fn chrome_binary() -> Option<PathBuf> {
    if let Ok(value) = std::env::var("USELESS_CHROME") {
        let path = PathBuf::from(value);
        if path.is_file() {
            return Some(path);
        }
    }
    let mut candidates = vec![
        PathBuf::from("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"),
        PathBuf::from("/Applications/Chromium.app/Contents/MacOS/Chromium"),
        PathBuf::from("/usr/bin/chromium"),
        PathBuf::from("/usr/bin/chromium-browser"),
        PathBuf::from("/usr/bin/google-chrome"),
        PathBuf::from("/usr/bin/google-chrome-stable"),
    ];
    for name in [
        "chromium",
        "chromium-browser",
        "google-chrome",
        "google-chrome-stable",
        "chrome",
    ] {
        if which(name) {
            candidates.push(PathBuf::from(name));
        }
    }
    candidates.into_iter().find(|path| {
        if path.components().count() == 1 {
            which(path.to_str().unwrap_or(""))
        } else {
            path.is_file()
        }
    })
}

fn extract_title(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<title")?;
    let start = html[start..].find('>')? + start + 1;
    let end = lower[start..].find("</title>")? + start;
    Some(collapse(&html[start..end]))
}

fn extract_text(html: &str) -> String {
    let cleaned = strip_block(html, "script");
    let cleaned = strip_block(&cleaned, "style");
    let mut out = String::new();
    let mut in_tag = false;
    for ch in cleaned.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
        if out.len() > 1800 {
            break;
        }
    }
    collapse(&out)
}

fn strip_block(html: &str, tag: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut out = String::new();
    let mut i = 0;
    while i < html.len() {
        if let Some(rel) = lower[i..].find(&open) {
            let start = i + rel;
            out.push_str(&html[i..start]);
            if let Some(end_rel) = lower[start..].find(&close) {
                i = start + end_rel + close.len();
            } else {
                break;
            }
        } else {
            out.push_str(&html[i..]);
            break;
        }
    }
    out
}

fn extract_links(html: &str, base: &str) -> Vec<String> {
    let mut links = Vec::new();
    let lower = html.to_ascii_lowercase();
    let mut from = 0;
    while let Some(rel) = lower[from..].find("href=") {
        let at = from + rel + 5;
        let raw = html.get(at..).unwrap_or("");
        let quote = raw.chars().next().unwrap_or(' ');
        let value = if quote == '"' || quote == '\'' {
            raw[1..].split(quote).next().unwrap_or("")
        } else {
            raw.split_whitespace().next().unwrap_or("")
        };
        if value.contains('<') || value.contains('>') || value.contains(' ') {
            from = at + 1;
            continue;
        }
        if let Some(abs) = absolutize(base, value) {
            if !links.contains(&abs) {
                links.push(abs);
            }
        }
        from = at + 1;
        if links.len() >= 20 {
            break;
        }
    }
    links
}

fn rewrite_html(html: &str, base: &str) -> String {
    let mut out = String::from(
        "<base target=\"_self\"><meta charset=\"utf-8\"><style>body{font-family:sans-serif;margin:16px;}</style>",
    );
    let lower = html.to_ascii_lowercase();
    let mut i = 0;
    while i < html.len() {
        if let Some(rel) = lower[i..].find("href=") {
            let at = i + rel;
            out.push_str(&html[i..at + 5]);
            let rewritten = rewrite_attr(&html[at + 5..], base);
            out.push_str(&rewritten.0);
            i = at + 5 + rewritten.1;
        } else {
            out.push_str(&html[i..]);
            break;
        }
    }
    out
}

fn rewrite_attr(raw: &str, base: &str) -> (String, usize) {
    let quote = raw.chars().next().unwrap_or(' ');
    if quote == '"' || quote == '\'' {
        let rest = &raw[1..];
        let end = rest.find(quote).unwrap_or(rest.len());
        let value = &rest[..end];
        let href = proxy_href(base, value);
        (format!("{quote}{href}{quote}"), 1 + end + 1)
    } else {
        let end = raw
            .find(|ch: char| ch.is_whitespace() || ch == '>')
            .unwrap_or(raw.len());
        let value = &raw[..end];
        (proxy_href(base, value), end)
    }
}

fn proxy_href(base: &str, value: &str) -> String {
    match absolutize(base, value) {
        Some(href) => format!("/api/browse?url={}", urlencoding(&href)),
        None => value.to_string(),
    }
}

fn absolutize(base: &str, value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty()
        || value.starts_with('#')
        || value.starts_with("javascript:")
        || value.starts_with("data:")
        || value.starts_with("mailto:")
        || value.starts_with("blob:")
        || value.starts_with("about:")
    {
        return None;
    }
    if value.starts_with("http://") || value.starts_with("https://") {
        return Some(value.to_string());
    }
    if value.starts_with("//") {
        let scheme = if base.starts_with("https://") {
            "https:"
        } else {
            "http:"
        };
        return Some(format!("{scheme}{value}"));
    }
    let origin = origin_of(base)?;
    if value.starts_with('/') {
        return Some(format!("{origin}{value}"));
    }
    let parent = base.rsplit_once('/').map(|(head, _)| head).unwrap_or(base);
    Some(format!("{parent}/{value}"))
}

fn origin_of(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let host = rest.split('/').next()?;
    let scheme = if url.starts_with("https://") {
        "https://"
    } else {
        "http://"
    };
    Some(format!("{scheme}{host}"))
}

fn urlencoding(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn workspace_file(home: &Home, relative: &str) -> Result<PathBuf, String> {
    if relative.starts_with('/') || relative.contains("..") {
        return Err("path escapes the workspace".into());
    }
    crate::paths::confined_join(&home.workspace_dir(), Path::new(relative))
        .map_err(|_| "path escapes the workspace".into())
}

fn collapse(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn stamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_secs())
        .unwrap_or(0)
}

fn macos_cameras() -> Vec<Camera> {
    let output = Command::new("ffmpeg")
        .args(["-f", "avfoundation", "-list_devices", "true", "-i", ""])
        .stdin(Stdio::null())
        .output();
    let Ok(output) = output else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&output.stderr);
    let mut cameras = Vec::new();
    let mut video = false;
    for line in text.lines() {
        if line.contains("AVFoundation video devices") {
            video = true;
            continue;
        }
        if line.contains("AVFoundation audio devices") {
            break;
        }
        if !video {
            continue;
        }
        if let Some(start) = line.rfind('[') {
            let rest = &line[start + 1..];
            if let Some(end) = rest.find(']') {
                let index = rest[..end].trim();
                let name = rest[end + 1..].trim();
                if index.chars().all(|ch| ch.is_ascii_digit())
                    && !name.is_empty()
                    && !name.to_ascii_lowercase().contains("capture screen")
                {
                    cameras.push(Camera {
                        name: name.to_string(),
                        path: index.to_string(),
                    });
                }
            }
        }
    }
    cameras
}

fn which(name: &str) -> bool {
    Command::new("sh")
        .args(["-c", &format!("command -v {name} >/dev/null 2>&1")])
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn run_ok(command: &mut Command) -> Result<(), String> {
    run_ok_for(command, Duration::from_secs(12))
}

fn run_ok_for(command: &mut Command, limit: Duration) -> Result<(), String> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|err| err.to_string())?;
    let started = Instant::now();
    loop {
        if started.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err("timed out".into());
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut err = String::new();
                if let Some(mut stderr) = child.stderr.take() {
                    use std::io::Read;
                    let _ = stderr.read_to_string(&mut err);
                }
                if status.success() {
                    return Ok(());
                }
                return Err(err.trim().chars().take(200).collect());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(err) => return Err(err.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_title_text_and_links() {
        let html = r#"<html><title>Hello</title><a href="/next">n</a><p>Body text</p></html>"#;
        assert_eq!(extract_title(html).as_deref(), Some("Hello"));
        assert!(extract_text(html).contains("Body text"));
        assert!(
            !extract_text("<style>body{color:red}</style><p>Visible</p>").contains("color:red")
        );
        let links = extract_links(html, "https://example.com/docs");
        assert_eq!(links, vec!["https://example.com/next".to_string()]);
        let rewritten = rewrite_html(
            r#"<link rel="icon" href="data:,"><a href="/next">n</a>"#,
            "https://example.com/",
        );
        assert!(rewritten.contains("href=\"data:,\""), "{rewritten}");
        assert!(
            rewritten.contains("/api/browse?url=https%3A%2F%2Fexample.com%2Fnext"),
            "{rewritten}"
        );
        assert_eq!(normalize_target("google"), "https://www.google.com");
        assert_eq!(normalize_target("amazon"), "https://www.amazon.com");
        assert_eq!(normalize_target("example.com"), "https://example.com");
        assert_eq!(parse_url("google").unwrap().href, "https://www.google.com");
    }
}
