use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn interpreter(kind: Kind) -> Result<PathBuf, String> {
    match kind {
        Kind::Python => which_path("python3").ok_or_else(|| "python3 is not installed".into()),
        Kind::JavaScript => which_path("node")
            .or_else(|| which_path("nodejs"))
            .ok_or_else(|| "javascript runtime is not installed".into()),
    }
}

#[derive(Clone, Copy)]
pub enum Kind {
    Python,
    JavaScript,
}

pub fn confine(
    command: &mut Command,
    workspace: &Path,
    interpreter: &Path,
    home_root: &Path,
) -> Result<(), String> {
    let workspace = workspace.canonicalize().map_err(|err| err.to_string())?;
    let home_root = home_root
        .canonicalize()
        .unwrap_or_else(|_| home_root.to_path_buf());
    #[cfg(target_os = "macos")]
    {
        wrap_macos(command, &workspace, interpreter, &home_root)?;
        Ok(())
    }
    #[cfg(target_os = "linux")]
    {
        apply_linux(command, workspace, home_root)?;
        let _ = interpreter;
        Ok(())
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = (command, workspace, interpreter, home_root);
        Err("code jail is not available on this machine".into())
    }
}

#[cfg(target_os = "macos")]
fn wrap_macos(
    command: &mut Command,
    workspace: &Path,
    interpreter: &Path,
    home_root: &Path,
) -> Result<(), String> {
    if which_path("sandbox-exec").is_none() {
        return Err("code jail is not available on this machine".into());
    }
    let profile = workspace.join(".useless-code.sb");
    let workspace_text = sandbox_path(workspace);
    let home_text = sandbox_path(home_root);
    let interpreter_text = sandbox_path(interpreter);
    let body = format!(
        "(version 1)\n\
         (allow default)\n\
         (deny file-write*)\n\
         (allow file-write* (subpath \"{workspace_text}\") (literal \"/dev/null\") (literal \"/dev/dtracehelper\"))\n\
         (deny file-read* (literal \"{home_text}/owner.key\"))\n\
         (deny file-read* (subpath \"{home_text}/secrets\"))\n\
         (deny file-read* (subpath \"{home_text}/vault\"))\n\
         (deny process-exec (literal \"/bin/sh\") (literal \"/bin/bash\") (literal \"/bin/zsh\") (literal \"/usr/bin/sudo\") (literal \"/usr/bin/osascript\"))\n\
         (allow process-exec (literal \"{interpreter_text}\") (literal \"/usr/bin/python3\") (subpath \"/Library/Developer/CommandLineTools\") (subpath \"/opt/homebrew\") (subpath \"/usr/local\"))\n"
    );
    fs::write(&profile, body).map_err(|err| err.to_string())?;
    let program = command.get_program().to_os_string();
    let args: Vec<_> = command
        .get_args()
        .map(|value| value.to_os_string())
        .collect();
    *command = Command::new("sandbox-exec");
    command.arg("-f").arg(&profile).arg(program);
    for arg in args {
        command.arg(arg);
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn apply_linux(
    command: &mut Command,
    workspace: PathBuf,
    home_root: PathBuf,
) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    unsafe {
        command.pre_exec(move || landlock_or_namespace(&workspace, &home_root));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn restrict_linux(workspace: &Path, home_root: &Path) -> std::io::Result<()> {
    const SYS_CREATE: libc::c_long = 444;
    const SYS_ADD: libc::c_long = 445;
    const SYS_RESTRICT: libc::c_long = 446;
    const WRITE_BITS: u64 = 1 << 1
        | 1 << 4
        | 1 << 5
        | 1 << 6
        | 1 << 7
        | 1 << 8
        | 1 << 9
        | 1 << 10
        | 1 << 11
        | 1 << 12
        | 1 << 13
        | 1 << 14;
    #[repr(C)]
    struct Ruleset {
        handled_access_fs: u64,
    }
    #[repr(C)]
    struct PathBeneath {
        allowed_access: u64,
        parent_fd: i32,
    }
    let attr = Ruleset {
        handled_access_fs: WRITE_BITS,
    };
    let ruleset = unsafe { libc::syscall(SYS_CREATE, &attr, std::mem::size_of::<Ruleset>(), 0) };
    if ruleset < 0 {
        return Err(std::io::Error::last_os_error());
    }
    let add_path = |path: &Path| -> std::io::Result<()> {
        let file = fs::File::open(path)?;
        use std::os::fd::AsRawFd;
        let beneath = PathBeneath {
            allowed_access: WRITE_BITS,
            parent_fd: file.as_raw_fd(),
        };
        let rc = unsafe { libc::syscall(SYS_ADD, ruleset, 1, &beneath, 0) };
        if rc < 0 {
            Err(std::io::Error::last_os_error())
        } else {
            Ok(())
        }
    };
    add_path(workspace)?;
    let _ = home_root;
    if unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    let rc = unsafe { libc::syscall(SYS_RESTRICT, ruleset, 0) };
    if rc < 0 {
        return Err(std::io::Error::last_os_error());
    }
    unsafe {
        libc::close(ruleset as i32);
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn landlock_or_namespace(workspace: &Path, home_root: &Path) -> std::io::Result<()> {
    match restrict_linux(workspace, home_root) {
        Ok(()) => Ok(()),
        Err(err)
            if matches!(
                err.raw_os_error(),
                Some(libc::ENOSYS) | Some(libc::EOPNOTSUPP) | Some(libc::EPERM)
            ) =>
        {
            userns_readonly_root(workspace)
        }
        Err(err) => Err(err),
    }
}

#[cfg(target_os = "linux")]
fn userns_readonly_root(workspace: &Path) -> std::io::Result<()> {
    let uid = unsafe { libc::getuid() };
    let gid = unsafe { libc::getgid() };
    if unsafe { libc::unshare(libc::CLONE_NEWUSER | libc::CLONE_NEWNS) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    let _ = fs::write("/proc/self/setgroups", "deny");
    fs::write("/proc/self/uid_map", format!("0 {uid} 1"))?;
    fs::write("/proc/self/gid_map", format!("0 {gid} 1"))?;
    mount_call(None, "/", None, libc::MS_REC | libc::MS_PRIVATE, None)?;
    let workspace_c = path_c(workspace)?;
    mount_call(
        Some(&workspace_c),
        workspace.to_str().unwrap_or("."),
        None,
        libc::MS_BIND,
        None,
    )?;
    mount_call(
        None,
        "/",
        None,
        libc::MS_REMOUNT | libc::MS_RDONLY | libc::MS_BIND,
        None,
    )?;
    mount_call(
        Some(&workspace_c),
        workspace.to_str().unwrap_or("."),
        None,
        libc::MS_BIND,
        None,
    )?;
    mount_call(
        None,
        workspace.to_str().unwrap_or("."),
        None,
        libc::MS_REMOUNT | libc::MS_BIND,
        None,
    )?;
    if unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn path_c(path: &Path) -> std::io::Result<std::ffi::CString> {
    std::ffi::CString::new(path.to_str().unwrap_or("."))
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput))
}

#[cfg(target_os = "linux")]
fn mount_call(
    source: Option<&std::ffi::CString>,
    target: &str,
    fstype: Option<&str>,
    flags: libc::c_ulong,
    data: Option<&str>,
) -> std::io::Result<()> {
    let target = std::ffi::CString::new(target)
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
    let fstype = fstype
        .map(std::ffi::CString::new)
        .transpose()
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
    let data = data
        .map(std::ffi::CString::new)
        .transpose()
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
    let rc = unsafe {
        libc::mount(
            source
                .map(|value| value.as_ptr())
                .unwrap_or(std::ptr::null()),
            target.as_ptr(),
            fstype
                .as_ref()
                .map(|value| value.as_ptr())
                .unwrap_or(std::ptr::null()),
            flags,
            data.as_ref()
                .map(|value| value.as_ptr() as *const libc::c_void)
                .unwrap_or(std::ptr::null()),
        )
    };
    if rc != 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(target_os = "macos")]
fn sandbox_path(path: &Path) -> String {
    path.display().to_string().replace('"', "")
}

fn which_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}
