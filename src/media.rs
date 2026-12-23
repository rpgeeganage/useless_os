use crate::paths;
use crate::state::Home;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_COPY_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
pub struct MediaDisk {
    pub name: String,
    pub path: String,
}

pub fn stub_dir(home: &Home) -> PathBuf {
    home.root.join("media.stub")
}

pub fn list(home: &Home) -> Result<String, String> {
    serde_json::to_string_pretty(&disks(home)).map_err(|err| err.to_string())
}

pub(crate) fn source_file(home: &Home, target: &str) -> Result<PathBuf, String> {
    media_path(home, Some(target))
}

pub(crate) fn dest_file(home: &Home, dest_name: &str) -> Result<PathBuf, String> {
    workspace_path(home, dest_name)
}

pub fn copy_in(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    let source = media_path(home, target)?;
    let dest_name = text
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "workspace destination is required".to_string())?;
    let dest = workspace_path(home, dest_name)?;
    copy_any(&source, &dest)?;
    Ok(format!("copied {} into {dest_name}", target.unwrap_or("")))
}

pub fn copy_out(home: &Home, target: Option<&str>, text: Option<&str>) -> Result<String, String> {
    let source_name = target
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "workspace source is required".to_string())?;
    let source = workspace_path(home, source_name)?;
    let dest = media_path(home, text)?;
    copy_any(&source, &dest)?;
    Ok(format!("copied {source_name} to {}", text.unwrap_or("")))
}

fn disks(home: &Home) -> Vec<MediaDisk> {
    if stub_dir(home).is_dir() {
        return vec![MediaDisk {
            name: "stub".into(),
            path: "stub".into(),
        }];
    }
    let mut disks = Vec::new();
    for root in mount_roots() {
        let Ok(entries) = fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if skip_volume(&name) {
                continue;
            }
            disks.push(MediaDisk {
                name: name.clone(),
                path: name,
            });
        }
    }
    disks.sort_by(|left, right| left.name.cmp(&right.name));
    disks.dedup_by(|left, right| left.name == right.name);
    disks
}

fn media_path(home: &Home, target: Option<&str>) -> Result<PathBuf, String> {
    let raw = target.unwrap_or("").trim();
    if raw.is_empty() {
        return Err("disk path is required".into());
    }
    if raw.starts_with('/') || raw.contains("..") {
        return Err("path escapes the removable disk".into());
    }
    let mut parts = raw.splitn(2, '/');
    let disk = parts.next().unwrap_or("");
    let rest = parts.next().unwrap_or(".");
    let root = disk_root(home, disk)?;
    if rest == "." || rest.is_empty() {
        return Ok(root);
    }
    paths::confined_join(&root, Path::new(rest))
        .map_err(|_| "path escapes the removable disk".into())
}

fn disk_root(home: &Home, name: &str) -> Result<PathBuf, String> {
    if stub_dir(home).is_dir() {
        if name == "stub" {
            return Ok(stub_dir(home));
        }
        return Err(format!("no removable disk named {name}"));
    }
    disks(home)
        .into_iter()
        .find(|disk| disk.name == name)
        .map(|disk| {
            mount_roots()
                .into_iter()
                .map(|root| root.join(&disk.name))
                .find(|path| path.is_dir())
                .unwrap_or_else(|| PathBuf::from(&disk.name))
        })
        .filter(|path| path.is_dir())
        .ok_or_else(|| format!("no removable disk named {name}"))
}

fn workspace_path(home: &Home, target: &str) -> Result<PathBuf, String> {
    if target.starts_with('/') || target.contains("..") {
        return Err("path escapes the workspace".into());
    }
    if target == "." || target == "home" || target == "~" {
        return Ok(home.workspace_dir());
    }
    paths::confined_join(&home.workspace_dir(), Path::new(target))
        .map_err(|_| "path escapes the workspace".into())
}

fn copy_any(from: &Path, to: &Path) -> Result<(), String> {
    reject_link(from)?;
    if from.is_file() {
        let size = fs::metadata(from).map_err(|err| err.to_string())?.len();
        if size > MAX_COPY_BYTES {
            return Err("file is larger than 64 MB".into());
        }
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
        fs::copy(from, to).map_err(|err| err.to_string())?;
        return Ok(());
    }
    if !from.is_dir() {
        return Err("path is not a file or folder".into());
    }
    fs::create_dir_all(to).map_err(|err| err.to_string())?;
    for entry in fs::read_dir(from).map_err(|err| err.to_string())? {
        let entry = entry.map_err(|err| err.to_string())?;
        let name = entry.file_name();
        paths::confined_join(from, Path::new(&name))
            .map_err(|_| "path escapes the removable disk".to_string())?;
        copy_any(&entry.path(), &to.join(&name))?;
    }
    Ok(())
}

fn reject_link(path: &Path) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path).map_err(|err| err.to_string())?;
    if metadata.file_type().is_symlink() {
        return Err("path escapes the removable disk".into());
    }
    Ok(())
}

fn mount_roots() -> Vec<PathBuf> {
    let mut roots = vec![
        PathBuf::from("/media"),
        PathBuf::from("/run/media"),
        PathBuf::from("/mnt"),
        PathBuf::from("/Volumes"),
    ];
    if let Ok(user) = std::env::var("USER") {
        roots.push(PathBuf::from(format!("/media/{user}")));
        roots.push(PathBuf::from(format!("/run/media/{user}")));
    }
    roots
}

fn skip_volume(name: &str) -> bool {
    matches!(
        name,
        "Macintosh HD" | "Macintosh HD - Data" | "Recovery" | "Preboot" | "Update" | "VM" | "home"
    ) || name.starts_with('.')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_in_from_the_stub_disk() {
        let root = std::env::temp_dir().join(format!("useless-media-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("media.stub")).unwrap();
        fs::create_dir_all(root.join("workspace")).unwrap();
        fs::write(root.join("media.stub/note.txt"), "from disk\n").unwrap();
        let home = Home::new(&root);
        copy_in(&home, Some("stub/note.txt"), Some("note.txt")).unwrap();
        let copied = fs::read_to_string(root.join("workspace/note.txt")).unwrap();
        assert_eq!(copied, "from disk\n");
        let _ = fs::remove_dir_all(&root);
    }
}
