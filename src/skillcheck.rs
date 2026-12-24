use crate::state::Home;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Companion {
    pub actions: Vec<String>,
    pub check: String,
    pub max_tools: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckResult {
    NoEffect,
    AppliedUnverified,
    Mismatch,
    Verified,
}

pub fn load(path: &Path) -> Result<Companion, String> {
    let raw = fs::read_to_string(path).map_err(|err| err.to_string())?;
    let companion: Companion = serde_json::from_str(&raw).map_err(|err| err.to_string())?;
    if companion.check != "file_equals" {
        return Err("unknown check".into());
    }
    Ok(companion)
}

pub fn dispatch(
    companion: &Companion,
    tools_used: u32,
    wrote: bool,
    expected: &str,
    dest: &Path,
    read_ok: bool,
) -> CheckResult {
    if tools_used > companion.max_tools {
        return CheckResult::AppliedUnverified;
    }
    let actual = if read_ok {
        fs::read_to_string(dest).ok()
    } else {
        None
    };
    verify(wrote, expected, actual.as_deref(), read_ok)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BoundJob {
    pub skill_ref: String,
    pub check_id: String,
    pub tool_count: u32,
    pub result: String,
    pub reason: String,
    pub loaded: bool,
    pub expected: Option<String>,
}

pub fn bind(
    home: &Home,
    skill_ref: &str,
    companion: &Companion,
    expected: Option<&str>,
) -> Result<BoundJob, String> {
    let job = BoundJob {
        skill_ref: skill_ref.into(),
        check_id: companion.check.clone(),
        tool_count: 0,
        result: "loaded".into(),
        reason: String::new(),
        loaded: true,
        expected: expected.map(|value| value.to_string()),
    };
    save_job(home, &job)?;
    Ok(job)
}

pub fn after_write(
    home: &Home,
    dest: &Path,
    expected: &str,
    read_ok: bool,
) -> Result<Option<BoundJob>, String> {
    let Some(mut job) = load_job(home) else {
        return Ok(None);
    };
    if !job.loaded {
        return Ok(None);
    }
    job.tool_count = job.tool_count.saturating_add(1);
    let intended = job.expected.clone().unwrap_or_else(|| expected.to_string());
    let companion_path = home
        .vault_dir()
        .join("skills")
        .join(&job.skill_ref)
        .join("check.json");
    let companion = load(&companion_path)?;
    let verdict = dispatch(&companion, job.tool_count, true, &intended, dest, read_ok);
    job.result = match verdict {
        CheckResult::NoEffect => "no_effect",
        CheckResult::AppliedUnverified => "applied_unverified",
        CheckResult::Mismatch => "mismatch",
        CheckResult::Verified => "verified",
    }
    .into();
    job.reason = if job.result == "verified" {
        String::new()
    } else {
        job.result.clone()
    };
    save_job(home, &job)?;
    Ok(Some(job))
}

pub fn last(home: &Home) -> Option<BoundJob> {
    load_job(home)
}

fn job_path(home: &Home) -> PathBuf {
    if let Some(id) = crate::caller::current_caller() {
        home.mind_dir()
            .join("callers")
            .join(id)
            .join("skill-job.json")
    } else {
        home.mind_dir().join("skill-job.json")
    }
}

fn load_job(home: &Home) -> Option<BoundJob> {
    fs::read_to_string(job_path(home))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
}

fn save_job(home: &Home, job: &BoundJob) -> Result<(), String> {
    let path = job_path(home);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    fs::write(path, serde_json::to_vec_pretty(job).unwrap()).map_err(|err| err.to_string())
}

pub fn verify(wrote: bool, expected: &str, actual: Option<&str>, read_ok: bool) -> CheckResult {
    if !wrote {
        return CheckResult::NoEffect;
    }
    if !read_ok {
        return CheckResult::AppliedUnverified;
    }
    match actual {
        Some(bytes) if bytes == expected => CheckResult::Verified,
        Some(_) => CheckResult::Mismatch,
        None => CheckResult::AppliedUnverified,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f15_only_matching_readback_is_verified() {
        assert_eq!(verify(false, "a", None, true), CheckResult::NoEffect);
        assert_eq!(verify(true, "a", Some("b"), true), CheckResult::Mismatch);
        assert_eq!(
            verify(true, "a", None, false),
            CheckResult::AppliedUnverified
        );
        assert_eq!(verify(true, "a", Some("a"), true), CheckResult::Verified);
        assert!(load(Path::new("/no/such/companion.json")).is_err());
        let dir = std::env::temp_dir().join(format!("useless-f15-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("skill.json"),
            r#"{"actions":["file.write"],"check":"nope","max_tools":2}"#,
        )
        .unwrap();
        assert!(load(&dir.join("skill.json")).is_err());
        fs::write(
            dir.join("skill.json"),
            r#"{"actions":["file.write"],"check":"file_equals","max_tools":2}"#,
        )
        .unwrap();
        assert!(load(&dir.join("skill.json")).is_ok());
        let companion = load(&dir.join("skill.json")).unwrap();
        fs::write(dir.join("report.txt"), "ok").unwrap();
        assert_eq!(
            dispatch(&companion, 1, true, "ok", &dir.join("report.txt"), true),
            CheckResult::Verified
        );
        assert_eq!(
            dispatch(&companion, 1, true, "nope", &dir.join("report.txt"), true),
            CheckResult::Mismatch
        );
        assert_eq!(
            dispatch(&companion, 1, true, "ok", &dir.join("report.txt"), false),
            CheckResult::AppliedUnverified
        );
        assert_eq!(
            dispatch(&companion, 9, true, "ok", &dir.join("report.txt"), true),
            CheckResult::AppliedUnverified
        );
        let _ = fs::remove_dir_all(dir);
    }
}
