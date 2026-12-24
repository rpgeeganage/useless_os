use crate::policy::Policy;
use serde::Serialize;
use std::fs;
use std::process::{Command, Stdio};

#[derive(Debug, Serialize)]
pub struct PackagePreview {
    pub name: String,
    pub found: bool,
    pub installed: bool,
    pub version: Option<String>,
    pub summary: Option<String>,
    pub trusted: bool,
    pub archive: String,
    pub sources: Vec<String>,
    pub downloads: Vec<String>,
    pub note: String,
}

pub fn search(policy: &Policy, raw_name: &str) -> Result<PackagePreview, String> {
    let name = normalize_name(raw_name)?;
    if !apt_available() {
        return Err("the package manager is not available on this machine".into());
    }
    ensure_lists()?;
    if let Some(preview) = local_preview(&name)? {
        return Ok(preview);
    }
    if let Some(remote) = debian_catalog_lookup(policy, &name)? {
        ensure_lists_force()?;
        if let Some(preview) = local_preview(&name)? {
            return Ok(preview);
        }
        return Ok(PackagePreview {
            name: name.clone(),
            found: true,
            installed: false,
            version: None,
            summary: remote.summary,
            trusted: true,
            archive: "Debian".into(),
            sources: vec![remote.page],
            downloads: Vec::new(),
            note: "Debian knows this package, but it is not in the local archive yet.".into(),
        });
    }
    Ok(PackagePreview {
        name,
        found: false,
        installed: false,
        version: None,
        summary: None,
        trusted: false,
        archive: "Debian".into(),
        sources: configured_sources(),
        downloads: Vec::new(),
        note: "No trusted Debian source has this package. Nothing will be downloaded.".into(),
    })
}

pub fn install(policy: &Policy, raw_name: &str) -> Result<PackagePreview, String> {
    let mut preview = search(policy, raw_name)?;
    if !preview.found || !preview.trusted {
        return Err(preview.note);
    }
    if preview.installed {
        preview.note = format!(
            "{} is already installed from {}.",
            preview.name, preview.archive
        );
        return Ok(preview);
    }
    if preview.downloads.is_empty() {
        return Err("no trusted download URI is available for this package".into());
    }
    let version = preview
        .version
        .as_deref()
        .filter(|value| !value.is_empty() && *value != "(none)")
        .ok_or_else(|| "package version is unpinned".to_string())?;
    let pinned = format!("{}={}", preview.name, version);
    let output = Command::new("apt-get")
        .env("DEBIAN_FRONTEND", "noninteractive")
        .arg("install")
        .arg("-y")
        .arg("--no-install-recommends")
        .arg(&pinned)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|err| err.to_string())?;
    if !output.status.success() {
        return Err(format!(
            "package install failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    preview.installed = true;
    preview.note = format!(
        "Installed {} from {}.",
        preview.name,
        preview
            .downloads
            .first()
            .cloned()
            .unwrap_or(preview.archive.clone())
    );
    Ok(preview)
}

fn local_preview(name: &str) -> Result<Option<PackagePreview>, String> {
    let policy = apt_cache(&["policy", name])?;
    let candidate = policy_field(&policy, "Candidate:");
    if candidate.as_deref() == Some("(none)") || candidate.is_none() {
        let show = apt_cache(&["show", name]).unwrap_or_default();
        if show.trim().is_empty() {
            return Ok(None);
        }
    }
    let version = candidate.filter(|value| value != "(none)");
    if version.is_none() {
        return Ok(None);
    }
    let show = apt_cache(&["show", name]).unwrap_or_default();
    let sources = policy_sources(&policy);
    let trusted_hosts = trusted_hosts();
    let downloads = print_uris(name)?;
    let shown_sources = if sources.is_empty() {
        configured_sources()
    } else {
        sources
    };
    let installed = package_installed(name);
    let sources_trusted = !shown_sources.is_empty()
        && shown_sources
            .iter()
            .all(|source| source_trusted(source, &trusted_hosts));
    let downloads_trusted = downloads
        .iter()
        .all(|uri| uri_host_trusted(uri, &trusted_hosts));
    let trusted = sources_trusted && downloads_trusted && (!downloads.is_empty() || installed);
    Ok(Some(PackagePreview {
        name: name.into(),
        found: true,
        installed,
        version,
        summary: show_field(&show, "Description-en:").or_else(|| show_field(&show, "Description:")),
        trusted,
        archive: "Debian".into(),
        sources: shown_sources,
        downloads,
        note: if installed && trusted {
            "This package is already installed from the configured Debian archive.".into()
        } else if trusted {
            "This package comes from the configured Debian archive.".into()
        } else {
            "The package source is not a trusted Debian archive.".into()
        },
    }))
}

struct RemoteHit {
    page: String,
    summary: Option<String>,
}

fn debian_catalog_lookup(policy: &Policy, name: &str) -> Result<Option<RemoteHit>, String> {
    if !policy.allows_host("packages.debian.org") {
        return Ok(None);
    }
    let page = format!("https://packages.debian.org/trixie/{name}");
    let output = Command::new("curl")
        .arg("-fsSL")
        .arg("--max-time")
        .arg("15")
        .arg(&page)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|err| err.to_string())?;
    if !output.status.success() {
        return Ok(None);
    }
    let html = String::from_utf8_lossy(&output.stdout);
    if html.contains("No such package") || !html.to_lowercase().contains(name) {
        return Ok(None);
    }
    Ok(Some(RemoteHit {
        page,
        summary: Some("Listed in the Debian package catalog.".into()),
    }))
}

pub fn normalize_name(raw: &str) -> Result<String, String> {
    let name = raw.trim().to_lowercase();
    if name.is_empty()
        || name.len() > 64
        || !name.chars().all(|ch| {
            ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '+' | '.' | '-')
        })
        || name.starts_with('-')
    {
        return Err("package name is invalid".into());
    }
    Ok(name)
}

fn apt_available() -> bool {
    which("apt-get") && which("apt-cache")
}

fn ensure_lists() -> Result<(), String> {
    let empty = fs::read_dir("/var/lib/apt/lists")
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .all(|entry| entry.file_name() == "partial" || entry.file_name() == "lock")
        })
        .unwrap_or(true);
    if empty {
        ensure_lists_force()?;
    }
    Ok(())
}

fn ensure_lists_force() -> Result<(), String> {
    let output = Command::new("apt-get")
        .arg("update")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|err| err.to_string())?;
    if !output.status.success() {
        return Err(format!(
            "package lists could not be updated: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

fn apt_cache(args: &[&str]) -> Result<String, String> {
    let output = Command::new("apt-cache")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|err| err.to_string())?;
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn print_uris(name: &str) -> Result<Vec<String>, String> {
    let output = Command::new("apt-get")
        .arg("install")
        .arg("--print-uris")
        .arg("-y")
        .arg("--no-install-recommends")
        .arg(name)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|err| err.to_string())?;
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let mut uris = Vec::new();
    for line in text.lines() {
        if let Some(start) = line.find('\'') {
            if let Some(end) = line[start + 1..].find('\'') {
                let uri = &line[start + 1..start + 1 + end];
                if uri.starts_with("http://") || uri.starts_with("https://") {
                    uris.push(uri.to_string());
                }
            }
        }
    }
    Ok(uris)
}

fn package_installed(name: &str) -> bool {
    Command::new("dpkg-query")
        .arg("-W")
        .arg("-f=${Status}")
        .arg(name)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()
        .map(|output| String::from_utf8_lossy(&output.stdout).contains("install ok installed"))
        .unwrap_or(false)
}

fn policy_field(raw: &str, key: &str) -> Option<String> {
    raw.lines().find_map(|line| {
        line.trim()
            .strip_prefix(key)
            .map(|value| value.trim().to_string())
    })
}

fn policy_sources(raw: &str) -> Vec<String> {
    let mut sources = Vec::new();
    for line in raw.lines() {
        for part in line.split_whitespace() {
            if part.starts_with("http://") || part.starts_with("https://") {
                sources.push(part.trim_end_matches('/').to_string());
            }
        }
    }
    sources.sort();
    sources.dedup();
    sources
}

fn show_field(raw: &str, key: &str) -> Option<String> {
    raw.lines()
        .find_map(|line| line.strip_prefix(key).map(|value| value.trim().to_string()))
}

fn configured_sources() -> Vec<String> {
    let mut sources = Vec::new();
    for path in [
        "/etc/apt/sources.list",
        "/etc/apt/sources.list.d/debian.sources",
    ] {
        if let Ok(raw) = fs::read_to_string(path) {
            for line in raw.lines() {
                let line = line.trim();
                if line.starts_with('#') || line.is_empty() {
                    continue;
                }
                if let Some(rest) = line.strip_prefix("URIs:") {
                    sources.push(rest.trim().to_string());
                }
                for part in line.split_whitespace() {
                    if part.starts_with("http://") || part.starts_with("https://") {
                        sources.push(part.to_string());
                    }
                }
            }
        }
    }
    sources.sort();
    sources.dedup();
    sources
}

fn trusted_hosts() -> Vec<String> {
    let mut hosts = vec![
        "deb.debian.org".into(),
        "security.debian.org".into(),
        "deb.debian.org.".into(),
    ];
    for source in configured_sources() {
        if let Some(host) = uri_host(&source) {
            hosts.push(host);
        }
    }
    hosts.sort();
    hosts.dedup();
    hosts
}

fn source_trusted(source: &str, hosts: &[String]) -> bool {
    uri_host(source)
        .map(|host| hosts.iter().any(|allowed| allowed == &host))
        .unwrap_or(false)
}

fn uri_host_trusted(uri: &str, hosts: &[String]) -> bool {
    uri_host(uri)
        .map(|host| hosts.iter().any(|allowed| allowed == &host))
        .unwrap_or(false)
}

fn uri_host(uri: &str) -> Option<String> {
    let rest = uri
        .strip_prefix("https://")
        .or_else(|| uri.strip_prefix("http://"))?;
    let host = rest.split('/').next()?.split(':').next()?.trim();
    if host.is_empty() {
        None
    } else {
        Some(host.to_ascii_lowercase())
    }
}

fn which(name: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).any(|dir| dir.join(name).exists()))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::normalize_name;

    #[test]
    fn rejects_shell_like_package_names() {
        assert!(normalize_name("curl").is_ok());
        assert!(normalize_name("curl; rm -rf /").is_err());
        assert!(normalize_name("../curl").is_err());
    }
}
