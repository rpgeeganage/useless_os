use crate::jail::{self, Kind};
use crate::state::Home;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(30);
const OUTPUT_CAP: usize = 8000;

pub fn write(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    let path = code_path(home, target)?;
    let source = text.unwrap_or("");
    if source.trim().is_empty() {
        return Err("code text is required".into());
    }
    reject_system_source(source)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    fs::write(&path, source).map_err(|err| err.to_string())?;
    Ok(format!("wrote {}", relative(home, &path)))
}

pub fn run(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    home.ensure_layout().map_err(|err| err.to_string())?;
    let path = code_path(home, target)?;
    if !path.is_file() {
        return Err("code file is missing".into());
    }
    let source = fs::read_to_string(&path).map_err(|err| err.to_string())?;
    reject_system_source(&source)?;
    let kind = kind_of(&path)?;
    let interpreter = jail::interpreter(kind)?;
    let workspace = home
        .workspace_dir()
        .canonicalize()
        .map_err(|err| err.to_string())?;
    let mut command = Command::new(&interpreter);
    match kind {
        Kind::Python => {
            command.args(["-I", "-B"]);
        }
        Kind::JavaScript => {
            if node_supports_permission(&interpreter) {
                command.arg("--permission");
                command.arg(format!("--allow-fs-read={}", workspace.display()));
                if let Some(parent) = interpreter.parent() {
                    command.arg(format!("--allow-fs-read={}", parent.display()));
                }
                for path in [
                    "/usr",
                    "/opt/homebrew",
                    "/usr/local",
                    "/private",
                    "/var",
                    "/tmp",
                    "/Library",
                ] {
                    command.arg(format!("--allow-fs-read={path}"));
                }
                command.arg(format!("--allow-fs-write={}", workspace.display()));
            }
        }
    }
    command.arg(&path);
    if let Some(args) = text.map(str::trim).filter(|value| !value.is_empty()) {
        for arg in args.split_whitespace() {
            command.arg(arg);
        }
    }
    jail::confine(&mut command, &workspace, &interpreter, &home.root)?;
    command
        .current_dir(&workspace)
        .env_clear()
        .env("PATH", "/usr/bin:/bin:/usr/local/bin:/opt/homebrew/bin")
        .env("HOME", &workspace)
        .env("TMPDIR", workspace.join("tmp"))
        .env("USELESS_WORKSPACE", &workspace)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    fs::create_dir_all(workspace.join("tmp")).map_err(|err| err.to_string())?;
    run_capped(command)
}

fn code_path(home: &Home, target: Option<&str>) -> Result<std::path::PathBuf, String> {
    home.ensure_layout().map_err(|err| err.to_string())?;
    let target = target.unwrap_or("").trim();
    if target.is_empty() {
        return Err("code file is required".into());
    }
    if target.starts_with('/') || target.contains("..") {
        return Err("path escapes the workspace".into());
    }
    let path = crate::paths::confined_join(&home.workspace_dir(), Path::new(target))
        .map_err(|_| "path escapes the workspace".to_string())?;
    kind_of(&path)?;
    Ok(path)
}

fn node_supports_permission(interpreter: &Path) -> bool {
    Command::new(interpreter)
        .arg("--permission")
        .arg("-e")
        .arg("0")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn kind_of(path: &Path) -> Result<Kind, String> {
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if name.ends_with(".py") {
        Ok(Kind::Python)
    } else if name.ends_with(".js") {
        Ok(Kind::JavaScript)
    } else {
        Err("only python3 and javascript files can run".into())
    }
}

fn reject_system_source(source: &str) -> Result<(), String> {
    let lowered = source.to_ascii_lowercase();
    const BLOCKED: &[&str] = &[
        "os.system",
        "subprocess",
        "ctypes",
        "pty.",
        "child_process",
        "process.binding",
        "/etc/",
        "/usr/",
        "/bin/",
        "/sbin/",
        "/var/lib/useless",
        "owner.key",
        "secrets/",
    ];
    for item in BLOCKED {
        if lowered.contains(item) {
            return Err("code cannot change the system".into());
        }
    }
    Ok(())
}

fn relative(home: &Home, path: &Path) -> String {
    path.strip_prefix(home.workspace_dir())
        .unwrap_or(path)
        .display()
        .to_string()
}

fn run_capped(command: Command) -> Result<String, String> {
    let home = std::env::temp_dir();
    match crate::process::run_capped(command, TIMEOUT, OUTPUT_CAP, &home) {
        Ok(text) if text == "command finished" => Ok("code finished".into()),
        Ok(text) => Ok(text),
        Err(err) if err == "command timed out" => Err("code timed out".into()),
        Err(err) => Err(err.replace("command failed", "code failed")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_python_inside_the_workspace() {
        let root = std::env::temp_dir().join(format!("useless-code-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("workspace")).unwrap();
        let home = Home::new(&root);
        write(&home, Some("hello.py"), Some("print('hello-code')\n")).unwrap();
        let output = run(&home, Some("hello.py"), None).unwrap();
        assert!(output.contains("hello-code"), "{output}");
        let blocked = write(
            &home,
            Some("bad.py"),
            Some("import os\nos.system('touch /tmp/useless-pwn')\n"),
        );
        assert!(blocked.is_err());
        let _ = fs::remove_dir_all(&root);
    }
}
