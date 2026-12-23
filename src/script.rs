use crate::state::Home;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(30);
const OUTPUT_CAP: usize = 8000;

pub fn run(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    home.ensure_layout().map_err(|err| err.to_string())?;
    let workspace = home.workspace_dir();
    let target = target.unwrap_or("").trim();
    let mut command = if target.is_empty() || target == "inline" {
        let body = text.unwrap_or("").trim();
        if body.is_empty() {
            return Err("script text is required".into());
        }
        let mut command = Command::new("/bin/sh");
        command.arg("-c").arg(body);
        command
    } else {
        if target.starts_with('/') || target.contains("..") {
            return Err("path escapes the workspace".into());
        }
        let path = crate::paths::confined_join(&workspace, Path::new(target))
            .map_err(|_| "path escapes the workspace".to_string())?;
        if !path.is_file() {
            return Err("script file is missing".into());
        }
        let mut command = if is_executable(&path) {
            Command::new(&path)
        } else {
            let mut command = Command::new("/bin/sh");
            command.arg(&path);
            command
        };
        if let Some(args) = text.map(str::trim).filter(|value| !value.is_empty()) {
            for arg in args.split_whitespace() {
                command.arg(arg);
            }
        }
        command
    };
    command
        .current_dir(&workspace)
        .env("HOME", &workspace)
        .env("USELESS_WORKSPACE", &workspace)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let started = Instant::now();
    let mut child = command.spawn().map_err(|err| err.to_string())?;
    loop {
        if started.elapsed() > TIMEOUT {
            let _ = child.kill();
            return Err("script timed out".into());
        }
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(err) => return Err(err.to_string()),
        }
    }
    let output = child.wait_with_output().map_err(|err| err.to_string())?;
    let mut text = String::from_utf8_lossy(&output.stdout).to_string();
    let err = String::from_utf8_lossy(&output.stderr);
    if !err.trim().is_empty() {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(err.trim());
    }
    if text.len() > OUTPUT_CAP {
        text.truncate(OUTPUT_CAP);
        text.push_str("\n[truncated]");
    }
    if !output.status.success() {
        return Err(if text.trim().is_empty() {
            format!("script failed with {}", output.status)
        } else {
            text
        });
    }
    if text.trim().is_empty() {
        Ok("script finished".into())
    } else {
        Ok(text)
    }
}

fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path)
            .map(|metadata| metadata.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_an_inline_user_land_script() {
        let root = std::env::temp_dir().join(format!("useless-script-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("workspace")).unwrap();
        let home = Home::new(&root);
        let output = run(&home, Some("inline"), Some("echo hello-script")).unwrap();
        assert!(output.contains("hello-script"), "{output}");
        let _ = fs::remove_dir_all(&root);
    }
}
