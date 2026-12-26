use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum SkillError {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("skill pack is invalid: {0}")]
    Invalid(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub body: String,
}

#[derive(Debug, Clone)]
pub struct SkillPack {
    pub skills: Vec<Skill>,
    pub hash: String,
    pub blob: Vec<u8>,
}

#[derive(Debug, Deserialize)]
struct SkillFrontmatter {
    name: String,
    description: String,
}

pub fn load_pack(root: &Path) -> Result<SkillPack, SkillError> {
    let dir = root.join("skills");
    if !dir.exists() {
        return Ok(empty_pack());
    }
    reject_special(&dir, true)?;
    let mut names = Vec::new();
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        let path = entry.path();
        let file_name = entry.file_name().to_string_lossy().into_owned();
        reject_confined(&dir, &file_name)?;
        let metadata = fs::symlink_metadata(&path)?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(SkillError::Invalid(format!(
                "skill pack entry {file_name} must be a directory"
            )));
        }
        if !valid_name(&file_name) {
            return Err(SkillError::Invalid(format!(
                "skill name {file_name} is invalid"
            )));
        }
        names.push(file_name);
    }
    names.sort();
    let mut skills = Vec::new();
    let mut blob = Vec::new();
    for name in names {
        let skill_dir = dir.join(&name);
        let skill_md = skill_dir.join("SKILL.md");
        reject_confined(&skill_dir, "SKILL.md")?;
        if !skill_md.is_file() {
            return Err(SkillError::Invalid(format!(
                "skill {name} is missing SKILL.md"
            )));
        }
        let raw = fs::read_to_string(&skill_md)?;
        let (frontmatter, _) = parse_skill_md(&raw)?;
        if frontmatter.name != name {
            return Err(SkillError::Invalid(format!(
                "skill {name} name must match its directory"
            )));
        }
        hash_skill_dir(&skill_dir, &name, &mut blob)?;
        let companion = skill_dir.join("check.json");
        if companion.is_file() {
            crate::skillcheck::load(&companion).map_err(SkillError::Invalid)?;
        }
        skills.push(Skill {
            name,
            description: frontmatter.description,
            body: raw,
        });
    }
    Ok(SkillPack {
        hash: hash_bytes(&blob),
        skills,
        blob,
    })
}

pub fn catalog(pack: &SkillPack) -> String {
    if pack.skills.is_empty() {
        return "(no skills)".into();
    }
    pack.skills
        .iter()
        .map(|skill| format!("{}: {}", skill.name, skill.description))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn find<'a>(pack: &'a SkillPack, name: &str) -> Option<&'a Skill> {
    pack.skills.iter().find(|skill| skill.name == name)
}

pub fn install_pack(source_root: &Path, vault_root: &Path) -> Result<(), SkillError> {
    let pack = load_pack(source_root)?;
    let dest = vault_root.join("skills");
    if dest.exists() {
        fs::remove_dir_all(&dest)?;
    }
    if pack.skills.is_empty() {
        return Ok(());
    }
    copy_dir(&source_root.join("skills"), &dest)?;
    Ok(())
}

pub(crate) fn validate_role(raw: &str, target: &str) -> Result<String, String> {
    let (meta, body) = parse_skill_md(raw).map_err(|err| err.to_string())?;
    if meta.name != target || body.trim().is_empty() {
        return Err("SKILL.md needs a matching name and non-empty instructions".into());
    }
    Ok(body)
}

fn parse_skill_md(raw: &str) -> Result<(SkillFrontmatter, String), SkillError> {
    let raw = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let normalized = raw.replace("\r\n", "\n");
    let Some(rest) = normalized.strip_prefix("---\n") else {
        return Err(SkillError::Invalid(
            "SKILL.md must start with YAML frontmatter".into(),
        ));
    };
    let Some(end) = rest.find("\n---\n") else {
        return Err(SkillError::Invalid(
            "SKILL.md frontmatter is not closed".into(),
        ));
    };
    let yaml = &rest[..end];
    let body = rest[end + 5..].to_string();
    let fields = parse_frontmatter_fields(yaml)?;
    let name = fields
        .name
        .ok_or_else(|| SkillError::Invalid("SKILL.md name is required".into()))?;
    let description = fields
        .description
        .ok_or_else(|| SkillError::Invalid("SKILL.md description is required".into()))?;
    if !valid_name(&name) {
        return Err(SkillError::Invalid(format!("skill name {name} is invalid")));
    }
    let description_len = description.chars().count();
    if description_len == 0 || description_len > 1024 {
        return Err(SkillError::Invalid(
            "SKILL.md description must be 1-1024 characters".into(),
        ));
    }
    if let Some(compatibility) = fields.compatibility {
        let compatibility_len = compatibility.chars().count();
        if compatibility_len == 0 || compatibility_len > 500 {
            return Err(SkillError::Invalid(
                "SKILL.md compatibility must be 1-500 characters".into(),
            ));
        }
    }
    Ok((SkillFrontmatter { name, description }, body))
}

struct FrontmatterFields {
    name: Option<String>,
    description: Option<String>,
    compatibility: Option<String>,
}

fn parse_frontmatter_fields(yaml: &str) -> Result<FrontmatterFields, SkillError> {
    let mut fields = FrontmatterFields {
        name: None,
        description: None,
        compatibility: None,
    };
    let mut in_metadata = false;
    for raw_line in yaml.lines() {
        if raw_line.trim().is_empty() || raw_line.trim_start().starts_with('#') {
            continue;
        }
        if raw_line.starts_with(' ') || raw_line.starts_with('\t') {
            if in_metadata {
                continue;
            }
            return Err(SkillError::Invalid(
                "SKILL.md frontmatter has an unexpected nested field".into(),
            ));
        }
        in_metadata = false;
        let Some((key, value)) = raw_line.split_once(':') else {
            return Err(SkillError::Invalid(
                "SKILL.md frontmatter line is invalid".into(),
            ));
        };
        let key = key.trim();
        let value = unquote(value.trim());
        match key {
            "name" => fields.name = Some(value),
            "description" => fields.description = Some(value),
            "compatibility" => fields.compatibility = Some(value),
            "license" | "allowed-tools" => {}
            "metadata" => in_metadata = true,
            other => {
                return Err(SkillError::Invalid(format!(
                    "SKILL.md frontmatter field {other} is not allowed"
                )));
            }
        }
    }
    Ok(fields)
}

fn unquote(value: &str) -> String {
    value
        .strip_prefix('"')
        .and_then(|text| text.strip_suffix('"'))
        .or_else(|| {
            value
                .strip_prefix('\'')
                .and_then(|text| text.strip_suffix('\''))
        })
        .unwrap_or(value)
        .to_string()
}

fn hash_skill_dir(dir: &Path, prefix: &str, blob: &mut Vec<u8>) -> Result<(), SkillError> {
    let mut entries = Vec::new();
    collect_files(dir, PathBuf::from(prefix), &mut entries)?;
    entries.sort_by(|left, right| left.0.cmp(&right.0));
    for (relative, bytes) in entries {
        blob.extend_from_slice(relative.as_bytes());
        blob.push(0);
        blob.extend_from_slice(&bytes);
        blob.push(0);
    }
    Ok(())
}

fn collect_files(
    dir: &Path,
    prefix: PathBuf,
    entries: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), SkillError> {
    reject_special(dir, true)?;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        reject_confined(dir, &name)?;
        let relative = prefix.join(&name);
        let metadata = fs::symlink_metadata(&path)?;
        if metadata.file_type().is_symlink() {
            return Err(SkillError::Invalid(
                "skill path escapes the trusted source".into(),
            ));
        }
        if metadata.is_dir() {
            collect_files(&path, relative, entries)?;
        } else if metadata.is_file() {
            reject_hard_link(&metadata)?;
            entries.push((
                relative.to_string_lossy().replace('\\', "/"),
                fs::read(&path)?,
            ));
        } else {
            return Err(SkillError::Invalid(
                "skill pack contains an unsupported file".into(),
            ));
        }
    }
    Ok(())
}

fn copy_dir(source: &Path, dest: &Path) -> Result<(), SkillError> {
    fs::create_dir_all(dest)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let from = entry.path();
        let to = dest.join(entry.file_name());
        let metadata = fs::symlink_metadata(&from)?;
        if metadata.file_type().is_symlink() {
            return Err(SkillError::Invalid(
                "skill path escapes the trusted source".into(),
            ));
        }
        if metadata.is_dir() {
            copy_dir(&from, &to)?;
        } else {
            fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

fn empty_pack() -> SkillPack {
    SkillPack {
        skills: Vec::new(),
        hash: hash_bytes(&[]),
        blob: Vec::new(),
    }
}

pub(crate) fn valid_name(name: &str) -> bool {
    let len = name.chars().count();
    (1..=64).contains(&len)
        && !name.starts_with('-')
        && !name.ends_with('-')
        && !name.contains("--")
        && name
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
}

fn reject_special(path: &Path, want_dir: bool) -> Result<(), SkillError> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() || metadata.is_dir() != want_dir {
        return Err(SkillError::Invalid(
            "skill path escapes the trusted source".into(),
        ));
    }
    Ok(())
}

fn reject_confined(root: &Path, name: &str) -> Result<(), SkillError> {
    crate::paths::confined_join(root, Path::new(name))
        .map_err(|_| SkillError::Invalid("skill path escapes the trusted source".into()))?;
    Ok(())
}

fn reject_hard_link(metadata: &fs::Metadata) -> Result<(), SkillError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.is_file() && metadata.nlink() > 1 {
            return Err(SkillError::Invalid(
                "skill path escapes the trusted source".into(),
            ));
        }
    }
    let _ = metadata;
    Ok(())
}

fn hash_bytes(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}
