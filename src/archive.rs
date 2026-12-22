use crate::paths;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub fn pack(source: &Path, archive: &Path) -> Result<(), String> {
    reject_links(source)?;
    if archive.exists() {
        return Err("archive already exists".into());
    }
    if let Some(parent) = archive.parent() {
        fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    let parent = source
        .parent()
        .ok_or_else(|| "folder cannot be packed".to_string())?;
    let name = source
        .file_name()
        .ok_or_else(|| "folder cannot be packed".to_string())?;
    let output = Command::new("tar")
        .arg("-czf")
        .arg(archive)
        .arg("-C")
        .arg(parent)
        .arg(name)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|err| err.to_string())?;
    if !output.status.success() {
        let _ = fs::remove_file(archive);
        return Err(format!(
            "pack failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

pub fn unpack(archive: &Path, dest: &Path) -> Result<(), String> {
    if dest.exists() {
        return Err("unpack destination already exists".into());
    }
    check_members(archive)?;
    fs::create_dir_all(dest).map_err(|err| err.to_string())?;
    let output = Command::new("tar")
        .arg("-xzf")
        .arg(archive)
        .arg("-C")
        .arg(dest)
        .arg("--no-same-owner")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|err| err.to_string())?;
    if !output.status.success() {
        let _ = fs::remove_dir_all(dest);
        return Err(format!(
            "unpack failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    reject_links(dest)?;
    Ok(())
}

fn check_members(archive: &Path) -> Result<(), String> {
    let listing = Command::new("tar")
        .arg("-tzf")
        .arg(archive)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|err| err.to_string())?;
    if !listing.status.success() {
        return Err("archive is invalid".into());
    }
    let verbose = Command::new("tar")
        .arg("-tvzf")
        .arg(archive)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|err| err.to_string())?;
    if !verbose.status.success() {
        return Err("archive is invalid".into());
    }
    for line in String::from_utf8_lossy(&verbose.stdout).lines() {
        let kind = line.chars().next().unwrap_or(' ');
        if kind == 'l' || kind == 'h' {
            return Err("archive contains a link".into());
        }
    }
    for line in String::from_utf8_lossy(&listing.stdout).lines() {
        let member = line.trim();
        if member.is_empty() {
            continue;
        }
        let path = Path::new(member);
        if path.is_absolute()
            || path
                .components()
                .any(|component| matches!(component, std::path::Component::ParentDir))
        {
            return Err("archive path escapes the workspace".into());
        }
        paths::confined_join(Path::new("."), Path::new(member.trim_end_matches('/')))
            .map_err(|_| "archive path escapes the workspace".to_string())?;
    }
    Ok(())
}

fn reject_links(path: &Path) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path).map_err(|err| err.to_string())?;
    if metadata.file_type().is_symlink() {
        return Err("path escapes the workspace".into());
    }
    if metadata.is_file() {
        return paths::confined_join(
            path.parent().unwrap_or(path),
            Path::new(path.file_name().unwrap_or_default()),
        )
        .map(|_| ())
        .map_err(|_| "path escapes the workspace".into());
    }
    if metadata.is_dir() {
        for entry in fs::read_dir(path).map_err(|err| err.to_string())? {
            let entry = entry.map_err(|err| err.to_string())?;
            reject_links(&entry.path())?;
        }
    }
    Ok(())
}

pub fn archive_stem(name: &str) -> String {
    name.trim_end_matches(".tar.gz")
        .trim_end_matches(".tgz")
        .trim_end_matches(".tar")
        .to_string()
}

pub fn default_unpack_dir(archive: &Path) -> PathBuf {
    let name = archive
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("unpacked");
    PathBuf::from(archive_stem(name))
}
