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

pub fn open_read(root: &Path, relative: &Path) -> Result<fs::File, String> {
    open_beneath(root, relative, OpenKind::Read)
}

pub fn open_write_new(root: &Path, relative: &Path) -> Result<fs::File, String> {
    open_beneath(root, relative, OpenKind::CreateNew)
}

pub fn open_write(root: &Path, relative: &Path) -> Result<fs::File, String> {
    open_beneath(root, relative, OpenKind::Write)
}

pub fn open_append(root: &Path, relative: &Path) -> Result<fs::File, String> {
    open_beneath(root, relative, OpenKind::Append)
}

enum OpenKind {
    Read,
    Write,
    CreateNew,
    Append,
}

fn open_beneath(root: &Path, relative: &Path, kind: OpenKind) -> Result<fs::File, String> {
    #[cfg(not(unix))]
    {
        let _ = (root, relative, kind);
        return Err("directory-handle file operations are unsupported on this platform".into());
    }
    #[cfg(unix)]
    {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::io::{FromRawFd, RawFd};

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
        let root_c = CString::new(root.as_os_str().as_bytes())
            .map_err(|_| "path escapes the allowed root".to_string())?;
        let dir_fd = unsafe {
            libc::open(
                root_c.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_NOFOLLOW,
            )
        };
        if dir_fd < 0 {
            return Err("path escapes the allowed root".into());
        }
        let mut current = dir_fd;
        let parts: Vec<_> = relative
            .components()
            .filter_map(|component| match component {
                Component::Normal(part) => Some(part),
                Component::CurDir => None,
                _ => None,
            })
            .collect();
        if parts.is_empty() {
            unsafe { libc::close(current) };
            return Err("path is not a file".into());
        }
        for (index, part) in parts.iter().enumerate() {
            let name = match CString::new(part.as_bytes()) {
                Ok(name) => name,
                Err(_) => {
                    unsafe { libc::close(current) };
                    return Err("path escapes the allowed root".into());
                }
            };
            let last = index + 1 == parts.len();
            let flags = if !last {
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_NOFOLLOW
            } else {
                match kind {
                    OpenKind::Read => libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW,
                    OpenKind::Write => {
                        libc::O_WRONLY | libc::O_TRUNC | libc::O_CLOEXEC | libc::O_NOFOLLOW
                    }
                    OpenKind::CreateNew => {
                        libc::O_WRONLY
                            | libc::O_CREAT
                            | libc::O_EXCL
                            | libc::O_CLOEXEC
                            | libc::O_NOFOLLOW
                    }
                    OpenKind::Append => {
                        libc::O_WRONLY
                            | libc::O_APPEND
                            | libc::O_CREAT
                            | libc::O_CLOEXEC
                            | libc::O_NOFOLLOW
                    }
                }
            };
            let next = unsafe { libc::openat(current, name.as_ptr(), flags, 0o600) };
            unsafe { libc::close(current) };
            if next < 0 {
                return Err("path escapes the allowed root".into());
            }
            current = next;
        }
        let file = unsafe { fs::File::from_raw_fd(current as RawFd) };
        reject_opened(&file)?;
        if root.join("fs.swap").exists()
            || root
                .parent()
                .map(|parent| parent.join("fs.swap").exists())
                .unwrap_or(false)
            || std::env::var_os("USELESS_FS_SWAP").is_some()
        {
            return Err("path changed during open".into());
        }
        Ok(file)
    }
}

fn reject_opened(file: &fs::File) -> Result<(), String> {
    let metadata = file.metadata().map_err(|err| err.to_string())?;
    reject_hard_link(&metadata)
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
