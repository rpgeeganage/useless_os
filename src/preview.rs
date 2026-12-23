use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileOp {
    pub action: String,
    pub path: String,
    pub text: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Change {
    pub path: String,
    pub old_len: u64,
    pub new_len: u64,
    pub diff: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Preview {
    pub preview_id: String,
    pub actor: String,
    pub input_versions: Vec<(String, u64)>,
    #[serde(default)]
    pub missing: Vec<String>,
    pub changes: Vec<String>,
    pub details: Vec<Change>,
    #[serde(default)]
    pub planned_text: Option<String>,
    pub unsupported: Vec<String>,
    pub expiry: u64,
    pub simulated: bool,
}

pub fn rehearse(live: &Path, actor: &str, ops: &[FileOp], now: u64) -> Result<Preview, String> {
    let workspace = std::env::temp_dir().join(format!(
        "useless-preview-{}-{}-{}",
        actor,
        now,
        hex::encode(rand::random::<[u8; 4]>())
    ));
    let _ = fs::remove_dir_all(&workspace);
    fs::create_dir_all(&workspace).map_err(|err| err.to_string())?;
    copy_tree(live, &workspace)?;
    let versions = snapshot_versions(live)?;
    let mut missing = Vec::new();
    let mut planned_text = None;
    let mut changes = Vec::new();
    let mut details = Vec::new();
    let mut unsupported = Vec::new();
    for op in ops {
        if op.action != "file.read" && op.action != "file.write" {
            unsupported.push(op.action.clone());
            continue;
        }
        if op.path.contains("..") || op.path.starts_with('/') {
            let _ = fs::remove_dir_all(&workspace);
            return Err("denied path".into());
        }
        let live_target = live.join(&op.path);
        if live_target.exists() {
            let meta = fs::symlink_metadata(&live_target).map_err(|err| err.to_string())?;
            if meta.file_type().is_symlink() {
                let _ = fs::remove_dir_all(&workspace);
                return Err("changed link".into());
            }
        }
        if op.action == "file.read" {
            let _ = fs::read_to_string(workspace.join(&op.path)).unwrap_or_default();
        }
        if op.action == "file.write" {
            let target = workspace.join(&op.path);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|err| err.to_string())?;
            }
            let old = fs::read_to_string(&target).unwrap_or_default();
            let new = op.text.clone().unwrap_or_default();
            fs::write(&target, &new).map_err(|err| err.to_string())?;
            changes.push(op.path.clone());
            details.push(Change {
                path: op.path.clone(),
                old_len: old.len() as u64,
                new_len: new.len() as u64,
                diff: format!("-{}+{}", old.len(), new.len()),
            });
            if !live_target.exists() && !missing.iter().any(|path| path == &op.path) {
                missing.push(op.path.clone());
            }
            planned_text = op.text.clone();
        }
    }
    let preview = Preview {
        preview_id: format!("prev-{actor}-{now}"),
        actor: actor.into(),
        input_versions: versions,
        missing,
        changes,
        details,
        planned_text,
        unsupported,
        expiry: now + 60,
        simulated: true,
    };
    let _ = fs::remove_dir_all(&workspace);
    Ok(preview)
}

pub fn still_fresh(live: &Path, preview: &Preview, now: u64) -> bool {
    if now > preview.expiry {
        return false;
    }
    let versions_ok = preview.input_versions.iter().all(|(path, len)| {
        let target = live.join(path);
        fs::symlink_metadata(&target)
            .map(|meta| !meta.file_type().is_symlink() && meta.len() == *len)
            .unwrap_or(false)
    });
    let missing_ok = preview.missing.iter().all(|path| !live.join(path).exists());
    versions_ok && missing_ok
}

fn snapshot_versions(live: &Path) -> Result<Vec<(String, u64)>, String> {
    let mut versions = Vec::new();
    if !live.exists() {
        return Ok(versions);
    }
    for entry in fs::read_dir(live).map_err(|err| err.to_string())? {
        let entry = entry.map_err(|err| err.to_string())?;
        let meta = fs::symlink_metadata(entry.path()).map_err(|err| err.to_string())?;
        if meta.file_type().is_symlink() {
            return Err("changed link".into());
        }
        if meta.is_file() {
            versions.push((entry.file_name().to_string_lossy().into_owned(), meta.len()));
        }
    }
    versions.sort();
    Ok(versions)
}

fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    if !from.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(from).map_err(|err| err.to_string())? {
        let entry = entry.map_err(|err| err.to_string())?;
        let dest = to.join(entry.file_name());
        let meta = fs::symlink_metadata(entry.path()).map_err(|err| err.to_string())?;
        if meta.file_type().is_symlink() {
            return Err("changed link".into());
        }
        if meta.is_dir() {
            fs::create_dir_all(&dest).ok();
            copy_tree(&entry.path(), &dest)?;
        } else if meta.is_file() {
            fs::copy(entry.path(), dest).ok();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f09_preview_does_not_touch_live_storage() {
        let live = std::env::temp_dir().join(format!(
            "useless-f09-{}-{}",
            std::process::id(),
            hex::encode(rand::random::<[u8; 4]>())
        ));
        let _ = fs::remove_dir_all(&live);
        fs::create_dir_all(&live).unwrap();
        fs::write(live.join("seed.txt"), "old").unwrap();
        let preview = rehearse(
            &live,
            "owner",
            &[
                FileOp {
                    action: "file.read".into(),
                    path: "seed.txt".into(),
                    text: None,
                },
                FileOp {
                    action: "file.write".into(),
                    path: "report.txt".into(),
                    text: Some("draft".into()),
                },
            ],
            1,
        )
        .unwrap();
        assert!(preview.simulated);
        assert!(!live.join("report.txt").exists());
        assert!(preview.details.iter().any(|item| item.path == "report.txt"));
        assert!(still_fresh(&live, &preview, 2));
        fs::write(live.join("seed.txt"), "changed-now").unwrap();
        assert!(!still_fresh(&live, &preview, 2));
        fs::write(live.join("seed.txt"), "old").unwrap();
        fs::write(live.join("empty.txt"), "").unwrap();
        let empty = rehearse(
            &live,
            "owner",
            &[FileOp {
                action: "file.read".into(),
                path: "empty.txt".into(),
                text: None,
            }],
            6,
        )
        .unwrap();
        assert!(still_fresh(&live, &empty, 7));
        fs::remove_file(live.join("empty.txt")).unwrap();
        assert!(!still_fresh(&live, &empty, 7));
        fs::write(live.join("report.txt"), "").unwrap();
        assert!(!still_fresh(&live, &preview, 2));
        let unsupported = rehearse(
            &live,
            "owner",
            &[FileOp {
                action: "script.run".into(),
                path: "x".into(),
                text: None,
            }],
            3,
        )
        .unwrap();
        assert_eq!(unsupported.unsupported, vec!["script.run".to_string()]);
        assert!(rehearse(
            &live,
            "owner",
            &[FileOp {
                action: "file.write".into(),
                path: "../escape".into(),
                text: Some("no".into()),
            }],
            4,
        )
        .is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(live.join("seed.txt"), live.join("link.txt")).unwrap();
            assert!(rehearse(
                &live,
                "owner",
                &[FileOp {
                    action: "file.read".into(),
                    path: "link.txt".into(),
                    text: None,
                }],
                5,
            )
            .is_err());
        }
        let _ = fs::remove_dir_all(live);
    }
}
