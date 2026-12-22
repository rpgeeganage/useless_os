use std::fs;
use std::path::{Component, Path, PathBuf};

pub fn confined_join(root: &Path, relative: &Path) -> Result<PathBuf, String> {
    if relative.as_os_str().is_empty()
        || relative.is_absolute()
        || relative.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err("path escapes the allowed root".into());
    }

    reject_symlink(root)?;
    let mut current = root.to_path_buf();
    for component in relative.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(part) => {
                current.push(part);
                reject_symlink(&current)?;
            }
            _ => return Err("path escapes the allowed root".into()),
        }
    }
    Ok(current)
}

fn reject_symlink(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            Err("path escapes the allowed root".into())
        }
        Ok(metadata) => reject_hard_link(&metadata),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err.to_string()),
    }
}

fn reject_hard_link(metadata: &fs::Metadata) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.is_file() && metadata.nlink() > 1 {
            return Err("path escapes the allowed root".into());
        }
    }
    let _ = metadata;
    Ok(())
}
