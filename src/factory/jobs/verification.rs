//! Acceptance rules, isolated runs and private receipts for verification jobs.
use super::matches_output;
use crate::bundle::Bundle;
use crate::{
    caller,
    context::Origin,
    factory::Isolation,
    paths,
    state::{write_private, Home},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Seek, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

#[path = "receipt.rs"]
pub(super) mod receipt;

const MAX_TEXT: usize = 1024;
const MAX_CASES: usize = 12;
const MAX_WATCHED: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Regression,
    Fix,
    Feature,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Observation {
    Output(String),
    Absent,
    #[allow(dead_code)]
    Missing,
    #[allow(dead_code)]
    Skipped,
    Truncated,
    ExecutionError,
}

impl Observation {
    fn output(&self) -> Option<&str> {
        match self {
            Self::Output(value) => Some(value),
            _ => None,
        }
    }

    fn incomplete(&self) -> bool {
        matches!(
            self,
            Self::Missing | Self::Skipped | Self::Truncated | Self::ExecutionError
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CaseDecision {
    Fail,
    Existing,
    Preserved,
    Repaired,
    Pass,
    Inconclusive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SuiteDecision {
    Pass,
    Fail,
    Inconclusive,
}

fn matched(observation: &Observation, expect: &str) -> Option<bool> {
    observation
        .output()
        .map(|output| matches_output(output, expect))
}

pub(super) fn decide_case(
    kind: Kind,
    base: &Observation,
    head: &Observation,
    expect: &str,
) -> CaseDecision {
    if head.incomplete() || (kind != Kind::Feature && base.incomplete()) {
        return CaseDecision::Inconclusive;
    }
    match kind {
        Kind::Regression => match (base, matched(head, expect)) {
            (_, None) => CaseDecision::Inconclusive,
            (Observation::Absent, Some(false)) => CaseDecision::Fail,
            (Observation::Absent, Some(true)) => CaseDecision::Pass,
            (_, Some(true)) if matched(base, expect) == Some(false) => CaseDecision::Repaired,
            (_, Some(true)) => CaseDecision::Preserved,
            (_, Some(false)) if matched(base, expect) == Some(false) => CaseDecision::Existing,
            (_, Some(false)) => CaseDecision::Fail,
        },
        Kind::Fix => match matched(base, expect) {
            Some(true) => CaseDecision::Inconclusive,
            Some(false) => match matched(head, expect) {
                Some(true) => CaseDecision::Pass,
                Some(false) => CaseDecision::Fail,
                None => CaseDecision::Inconclusive,
            },
            None => CaseDecision::Inconclusive,
        },
        Kind::Feature => match matched(head, expect) {
            Some(true) => CaseDecision::Pass,
            Some(false) => CaseDecision::Fail,
            None => CaseDecision::Inconclusive,
        },
    }
}

pub(super) fn decide_suite(cases: &[(Kind, CaseDecision)], review_flag: bool) -> SuiteDecision {
    let mut blocked = false;
    let mut uncertain = review_flag;
    let mut independent = false;
    for (kind, decision) in cases {
        match decision {
            CaseDecision::Fail => blocked = true,
            CaseDecision::Inconclusive => uncertain = true,
            CaseDecision::Pass if matches!(kind, Kind::Fix | Kind::Feature) => independent = true,
            CaseDecision::Existing
            | CaseDecision::Preserved
            | CaseDecision::Repaired
            | CaseDecision::Pass => {}
        }
    }
    if blocked {
        SuiteDecision::Fail
    } else if uncertain || !independent {
        SuiteDecision::Inconclusive
    } else {
        SuiteDecision::Pass
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ProjectCompare {
    pub existing: Vec<String>,
    pub regressions: Vec<String>,
    pub newly_failing: Vec<String>,
    pub removed: Vec<String>,
    pub newly_skipped: Vec<String>,
    pub recovered_skips: Vec<String>,
    pub repaired: Vec<String>,
    pub review_flag: bool,
    pub incomplete: bool,
}

fn suite_map(rows: &[(&str, &str)]) -> Result<BTreeMap<String, String>, String> {
    let mut map = BTreeMap::new();
    for (id, result) in rows {
        if id.is_empty()
            || !matches!(*result, "pass" | "fail" | "error" | "skip")
            || map
                .insert((*id).to_string(), (*result).to_string())
                .is_some()
        {
            return Err("invalid_verification".into());
        }
    }
    Ok(map)
}

fn failed_result(result: &str) -> bool {
    matches!(result, "fail" | "error")
}

#[cfg(test)]
pub(super) fn digest_watched(
    files: &BTreeMap<String, Vec<u8>>,
    watched: &[String],
) -> Result<String, String> {
    if watched.is_empty() || watched.len() > MAX_WATCHED {
        return Err("invalid_verification".into());
    }
    let mut hash = Sha256::new();
    for path in watched {
        let bytes = files.get(path).ok_or("invalid_verification")?;
        hash.update(path.as_bytes());
        hash.update([0]);
        hash.update(bytes);
        hash.update([0]);
    }
    Ok(hex::encode(hash.finalize()))
}

pub(super) fn compare_project_suites(
    base: &[(&str, &str)],
    head: &[(&str, &str)],
    base_complete: bool,
    head_complete: bool,
    watched_base: &str,
    watched_head: &str,
) -> Result<ProjectCompare, String> {
    let base = suite_map(base)?;
    let head = suite_map(head)?;
    let mut compare = ProjectCompare {
        existing: Vec::new(),
        regressions: Vec::new(),
        newly_failing: Vec::new(),
        removed: Vec::new(),
        newly_skipped: Vec::new(),
        recovered_skips: Vec::new(),
        repaired: Vec::new(),
        review_flag: watched_base != watched_head,
        incomplete: !base_complete || !head_complete,
    };
    if compare.incomplete {
        compare.review_flag = true;
        return Ok(compare);
    }
    for (id, base_result) in &base {
        match head.get(id) {
            None => compare.removed.push(id.clone()),
            Some(head_result) if head_result == "skip" && base_result != "skip" => {
                compare.newly_skipped.push(id.clone());
            }
            Some(head_result) if failed_result(base_result) && failed_result(head_result) => {
                compare.existing.push(id.clone());
            }
            Some(head_result) if !failed_result(base_result) && failed_result(head_result) => {
                compare.regressions.push(id.clone());
            }
            Some(head_result) if failed_result(base_result) && head_result == "pass" => {
                compare.repaired.push(id.clone());
            }
            Some(head_result) if base_result == "skip" && head_result == "pass" => {
                compare.recovered_skips.push(id.clone());
            }
            Some(_) => {}
        }
    }
    for (id, head_result) in &head {
        if !base.contains_key(id) && failed_result(head_result) {
            compare.newly_failing.push(id.clone());
        }
    }
    if !compare.removed.is_empty() || !compare.newly_skipped.is_empty() {
        compare.review_flag = true;
    }
    Ok(compare)
}

pub(super) fn decide_change(
    project: &ProjectCompare,
    cases: &[(Kind, CaseDecision)],
) -> SuiteDecision {
    if !project.regressions.is_empty() || !project.newly_failing.is_empty() {
        return SuiteDecision::Fail;
    }
    let mut rows = cases.to_vec();
    if project.incomplete {
        rows.push((Kind::Regression, CaseDecision::Inconclusive));
    }
    decide_suite(&rows, project.review_flag)
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct RequestRef {
    verification: String,
    version: String,
    isolation: Isolation,
}

impl std::fmt::Debug for RequestRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RequestRef")
            .field("verification", &self.verification)
            .field("version", &self.version)
            .field("isolation", &isolation_name(self.isolation))
            .finish()
    }
}

impl RequestRef {
    pub(super) fn isolation(&self) -> Isolation {
        self.isolation
    }
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct SourcePin {
    repo: String,
    revision: String,
    archive_sha256: String,
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum CaseKind {
    Regression,
    Fix,
    Feature,
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct CaseSpec {
    id: String,
    kind: CaseKind,
    input: String,
    expect: String,
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct CheckSpec {
    schema: u32,
    id: String,
    version: String,
    repo_id: u64,
    change: u64,
    allowed_callers: Vec<String>,
    isolation: Isolation,
    max_attempts: u8,
    base: SourcePin,
    head: SourcePin,
    runner: String,
    entry: String,
    watched: Vec<String>,
    dependency_sha256: String,
    suite: String,
    cases: Vec<CaseSpec>,
    // Operator opt-in: seconds of elapsed check time inside which one
    // diagnostic repeat of a failing public suite may start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    diagnostic_repeat_seconds: Option<u64>,
    // Operator opt-in lifetime for a signed, clear public baseline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    baseline_cache_seconds: Option<u64>,
    // Operator opt-in trusted test driver that runs in its own sandbox.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    driver: Option<DriverSpec>,
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct DriverSpec {
    protocol: String,
    source: SourcePin,
    entry: String,
    messages: u8,
    max_bytes: usize,
    deadline_seconds: u64,
}

impl DriverSpec {
    fn validate(&self, spec: &CheckSpec) -> Result<(), String> {
        let pin = &self.source;
        if self.protocol != "cli"
            || !opaque_id(&pin.repo)
            || !hex_len(&pin.revision, 40)
            || !hex_len(&pin.archive_sha256, 64)
            || [&spec.base, &spec.head].iter().any(|other| {
                other.repo == pin.repo
                    || other.archive_sha256 == pin.archive_sha256
                    || other.revision == pin.revision
            })
            || !safe_rel(&self.entry, true)
            || !(1..=8).contains(&self.messages)
            || !(1..=MAX_TEXT).contains(&self.max_bytes)
            || !(1..=120).contains(&self.deadline_seconds)
        {
            return Err("invalid_verification".into());
        }
        Ok(())
    }
}

impl std::fmt::Debug for CheckSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CheckSpec")
            .field("schema", &self.schema)
            .field("id", &self.id)
            .field("version", &self.version)
            .field("repo_id", &self.repo_id)
            .field("change", &self.change)
            .field("suite", &self.suite)
            .field("cases", &self.cases.len())
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Binding {
    pub policy: String,
    pub runtime: String,
    pub image: String,
    pub isolation: Isolation,
}

fn isolation_name(isolation: Isolation) -> &'static str {
    match isolation {
        Isolation::Managed => "managed",
        Isolation::Container => "container",
        Isolation::Gateway => "gateway",
        Isolation::Microvm => "microvm",
        Isolation::Gvisor => "gvisor",
    }
}

fn verifier_isolation(isolation: Isolation) -> bool {
    matches!(
        isolation,
        Isolation::Container | Isolation::Gvisor | Isolation::Microvm
    )
}

fn job_isolation(report: &Value) -> Result<Isolation, String> {
    let isolation = match report.get("isolation") {
        None => Isolation::Container,
        Some(value) => serde_json::from_value(value.clone()).map_err(|_| unavailable())?,
    };
    verifier_isolation(isolation)
        .then_some(isolation)
        .ok_or_else(unavailable)
}

fn opaque_id(value: &str) -> bool {
    let len = value.len();
    (1..=48).contains(&len)
        && !value.starts_with('-')
        && !value.ends_with('-')
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn hex_len(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn digest_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn safe_rel(path: &str, py: bool) -> bool {
    if path.is_empty()
        || path.starts_with('/')
        || path.starts_with('-')
        || path.contains('\\')
        || path.contains('\0')
    {
        return false;
    }
    if py && !path.ends_with(".py") {
        return false;
    }
    path.split('/')
        .all(|part| !part.is_empty() && part != "." && part != ".." && !part.starts_with('-'))
}

fn bounded_text(value: &str) -> bool {
    value.len() <= MAX_TEXT
}

pub(super) fn parse_request(text: &str) -> Result<RequestRef, String> {
    let req: RequestRef = serde_json::from_str(text).map_err(|_| "invalid_verification")?;
    if !opaque_id(&req.verification) || !opaque_id(&req.version) {
        return Err("invalid_verification".into());
    }
    if !verifier_isolation(req.isolation) {
        return Err("invalid_verification".into());
    }
    Ok(req)
}

pub(super) fn parse_spec(text: &str) -> Result<CheckSpec, String> {
    let spec: CheckSpec = serde_json::from_str(text).map_err(|_| "invalid_verification")?;
    spec.validate()?;
    Ok(spec)
}

impl CheckSpec {
    fn validate(&self) -> Result<(), String> {
        if self.schema != 1
            || !opaque_id(&self.id)
            || !opaque_id(&self.version)
            || self.repo_id == 0
            || self.change == 0
            || self.allowed_callers.is_empty()
            || !verifier_isolation(self.isolation)
            || !(1..=3).contains(&self.max_attempts)
            || self.runner != "python_unittest"
            || !safe_rel(&self.entry, true)
            || self.watched.is_empty()
            || self.watched.len() > MAX_WATCHED
            || !hex_len(&self.dependency_sha256, 64)
            || !opaque_id(&self.suite)
            || self.cases.is_empty()
            || self.cases.len() > MAX_CASES
        {
            return Err("invalid_verification".into());
        }
        if let Some(driver) = &self.driver {
            driver.validate(self)?;
        }
        if self
            .baseline_cache_seconds
            .is_some_and(|seconds| !(1..=3600).contains(&seconds))
        {
            return Err("invalid_verification".into());
        }
        if self
            .diagnostic_repeat_seconds
            .is_some_and(|seconds| !(1..=600).contains(&seconds))
        {
            return Err("invalid_verification".into());
        }
        if self
            .allowed_callers
            .iter()
            .any(|id| id.contains('*') || !crate::caller::safe_id(id))
        {
            return Err("invalid_verification".into());
        }
        let mut callers = BTreeSet::new();
        if self
            .allowed_callers
            .iter()
            .any(|id| !callers.insert(id.as_str()))
        {
            return Err("invalid_verification".into());
        }
        for pin in [&self.base, &self.head] {
            if !opaque_id(&pin.repo)
                || !hex_len(&pin.revision, 40)
                || !hex_len(&pin.archive_sha256, 64)
            {
                return Err("invalid_verification".into());
            }
        }
        if self.base.repo != self.head.repo || self.base.revision == self.head.revision {
            return Err("invalid_verification".into());
        }
        if self.watched.iter().any(|path| !safe_rel(path, false)) {
            return Err("invalid_verification".into());
        }
        let mut watched = BTreeSet::new();
        if self
            .watched
            .iter()
            .any(|path| !watched.insert(path.as_str()))
        {
            return Err("invalid_verification".into());
        }
        let mut ids = BTreeSet::new();
        for case in &self.cases {
            if !opaque_id(&case.id)
                || !ids.insert(case.id.as_str())
                || !bounded_text(&case.input)
                || !bounded_text(&case.expect)
            {
                return Err("invalid_verification".into());
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn digest(&self) -> Result<String, String> {
        let raw = serde_json::to_vec(self).map_err(|_| "invalid_verification")?;
        Ok(digest_hex(&raw))
    }
}

pub(super) fn attempt_identity(
    spec: &CheckSpec,
    spec_digest: &str,
    binding: &Binding,
) -> Result<String, String> {
    if !hex_len(spec_digest, 64)
        || !hex_len(&binding.policy, 64)
        || binding.runtime.is_empty()
        || binding.image.is_empty()
        || binding.isolation != spec.isolation
    {
        return Err("invalid_verification".into());
    }
    let encoded = format!(
        "useless.os/verification-attempt/v1\n\
         repo_id={}\nchange={}\n\
         base.repo={}\nbase.revision={}\nbase.archive={}\n\
         head.repo={}\nhead.revision={}\nhead.archive={}\n\
         runner={}\nentry={}\ndependency={}\n\
         suite={}\nversion={}\nspec={}\n\
         policy={}\nruntime={}\nimage={}\nisolation={}\n",
        spec.repo_id,
        spec.change,
        spec.base.repo,
        spec.base.revision,
        spec.base.archive_sha256,
        spec.head.repo,
        spec.head.revision,
        spec.head.archive_sha256,
        spec.runner,
        spec.entry,
        spec.dependency_sha256,
        spec.suite,
        spec.version,
        spec_digest,
        binding.policy,
        binding.runtime,
        binding.image,
        isolation_name(binding.isolation),
    );
    Ok(digest_hex(encoded.as_bytes()))
}

#[cfg(test)]
pub(super) fn reuse_allowed(previous: &str, current: &str) -> bool {
    hex_len(previous, 64) && previous == current
}

const UNAVAILABLE: &str = "verification_unavailable";
const MAX_SPEC: u64 = 64 * 1024;

fn unavailable() -> String {
    UNAVAILABLE.into()
}

fn owner_only_file(path: &Path) -> Result<(), String> {
    let meta = fs::symlink_metadata(path).map_err(|_| unavailable())?;
    if !meta.file_type().is_file() {
        return Err(unavailable());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o077 != 0 {
            return Err(unavailable());
        }
    }
    Ok(())
}

fn read_confined(home: &Home, relative: &str, max: u64) -> Result<Vec<u8>, String> {
    let path = paths::confined_join(&home.root, Path::new(relative)).map_err(|_| unavailable())?;
    owner_only_file(&path)?;
    let mut raw = vec![];
    paths::open_read(&home.root, Path::new(relative))
        .map_err(|_| unavailable())?
        .take(max + 1)
        .read_to_end(&mut raw)
        .map_err(|_| unavailable())?;
    if raw.len() as u64 > max {
        return Err(unavailable());
    }
    Ok(raw)
}

fn watched_archive_digest(
    home: &Home,
    alias: &str,
    revision: &str,
    watched: &[String],
) -> Result<String, String> {
    if watched.is_empty() || watched.len() > MAX_WATCHED {
        return Err(unavailable());
    }
    let relative = format!("factory/sources/{alias}/{revision}.tar.gz");
    let path = paths::confined_join(&home.root, Path::new(&relative)).map_err(|_| unavailable())?;
    owner_only_file(&path)?;
    let watched_json = serde_json::to_string(watched).map_err(|_| unavailable())?;
    let mut cmd = std::process::Command::new("python3");
    cmd.args([
            "-I",
            "-S",
            "-c",
            "import hashlib,json,sys,tarfile\narchive,watched=sys.argv[1],json.loads(sys.argv[2])\nh=hashlib.sha256()\nfound={}\nwith tarfile.open(archive,'r:gz') as src:\n    for member in src:\n        if not member.isfile():\n            continue\n        name=member.name.rstrip('/')\n        for path in watched:\n            if name==path or name.endswith('/'+path):\n                data=src.extractfile(member).read()\n                found[path]=data\nfor path in watched:\n    if path not in found:\n        raise SystemExit(2)\n    h.update(path.encode()); h.update(b'\\0'); h.update(found[path]); h.update(b'\\0')\nprint(h.hexdigest())\n",
            path.to_str().ok_or_else(unavailable)?,
            &watched_json,
        ]);
    let output = crate::process::run_with_input(
        cmd,
        std::time::Duration::from_secs(10),
        128,
        std::process::Stdio::null(),
    )
    .map_err(|_| unavailable())?;
    let digest = output.trim();
    if hex_len(digest, 64) {
        Ok(digest.to_string())
    } else {
        Err(unavailable())
    }
}

fn hash_archive(home: &Home, alias: &str, revision: &str) -> Result<String, String> {
    if !opaque_id(alias) || !hex_len(revision, 40) {
        return Err(unavailable());
    }
    let relative = format!("factory/sources/{alias}/{revision}.tar.gz");
    let path = paths::confined_join(&home.root, Path::new(&relative)).map_err(|_| unavailable())?;
    owner_only_file(&path)?;
    let mut file = paths::open_read(&home.root, Path::new(&relative)).map_err(|_| unavailable())?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 8192];
    let mut total = 0u64;
    loop {
        let n = file.read(&mut buf).map_err(|_| unavailable())?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > 24 * 1024 * 1024 {
            return Err(unavailable());
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn caller_allowed(spec: &CheckSpec) -> bool {
    match caller::current_caller() {
        Some(id) => spec.allowed_callers.iter().any(|allowed| allowed == &id),
        None => {
            matches!(
                caller::current_origin(),
                None | Some(Origin::Direct) | Some(Origin::OwnerChat)
            ) && spec
                .allowed_callers
                .iter()
                .any(|allowed| allowed == "operator")
        }
    }
}

pub(super) fn load(
    home: &Home,
    request: &RequestRef,
    expected_digest: Option<&str>,
) -> Result<(CheckSpec, String), String> {
    if !opaque_id(&request.verification) {
        return Err(unavailable());
    }
    let relative = format!("factory/verification/{}.json", request.verification);
    let raw = read_confined(home, &relative, MAX_SPEC)?;
    let spec = parse_spec(std::str::from_utf8(&raw).map_err(|_| unavailable())?)
        .map_err(|_| unavailable())?;
    if spec.id != request.verification
        || spec.version != request.version
        || spec.isolation != request.isolation
        || !caller_allowed(&spec)
    {
        return Err(unavailable());
    }
    let digest = digest_hex(&raw);
    if expected_digest.is_some_and(|expected| expected != digest) {
        return Err(unavailable());
    }
    leased(home, &spec.id, &digest)?;
    let pins = [&spec.base, &spec.head]
        .into_iter()
        .chain(spec.driver.as_ref().map(|driver| &driver.source));
    for pin in pins {
        if hash_archive(home, &pin.repo, &pin.revision)? != pin.archive_sha256 {
            return Err(unavailable());
        }
    }
    Ok((spec, digest))
}

/// Install a definition produced by an approved workflow without replacing another owner's.
pub(super) fn activate(
    home: &Home,
    spec: &Value,
    owner: &str,
    lease: &Value,
) -> Result<(), String> {
    let text = spec.to_string();
    let parsed = parse_spec(&text)?;
    for pin in [&parsed.base, &parsed.head] {
        if hash_archive(home, &pin.repo, &pin.revision)? != pin.archive_sha256 {
            return Err(unavailable());
        }
    }
    let folder = paths::confined_join(&home.root, Path::new("factory/verification"))?;
    let path = folder.join(format!("{}.json", parsed.id));
    let marker = folder.join(format!("owners/{}.json", parsed.id));
    let claim = json!({"owner": owner, "sha256": digest_hex(text.as_bytes()), "lease": lease});
    if marker.exists() {
        let held: Value = serde_json::from_slice(&fs::read(&marker).map_err(|_| unavailable())?)
            .map_err(|_| unavailable())?;
        if held["owner"] != owner {
            return Err("check_conflict".into());
        }
    } else if path.exists() {
        return Err("check_conflict".into());
    }
    write_private(&marker, &claim.to_string()).map_err(|_| unavailable())?;
    write_private(&path, &text).map_err(|_| unavailable())
}

fn leased(home: &Home, id: &str, digest: &str) -> Result<(), String> {
    let relative = format!("factory/verification/owners/{id}.json");
    let path = paths::confined_join(&home.root, Path::new(&relative)).map_err(|_| unavailable())?;
    if !path.exists() {
        return Ok(());
    }
    let held: Value = serde_json::from_slice(&read_confined(home, &relative, 4096)?)
        .map_err(|_| unavailable())?;
    let lease = &held["lease"];
    let record = format!(
        "factory/native/{}.json",
        held["owner"].as_str().ok_or_else(unavailable)?
    );
    let current = digest_hex(&read_confined(home, &record, 512 * 1024)?);
    if held["sha256"] != digest
        || lease["record"] != current
        || lease["expires"]
            .as_u64()
            .is_none_or(|at| super::now() / 1000 > at)
    {
        return Err(unavailable());
    }
    Ok(())
}

pub(super) fn withdraw(home: &Home, id: &str, owner: &str) -> Result<(), String> {
    if !opaque_id(id) {
        return Err(unavailable());
    }
    let folder = paths::confined_join(&home.root, Path::new("factory/verification"))?;
    let marker = folder.join(format!("owners/{id}.json"));
    if !marker.exists() {
        return Ok(());
    }
    let held: Value = serde_json::from_slice(&fs::read(&marker).map_err(|_| unavailable())?)
        .map_err(|_| unavailable())?;
    if held["owner"] != owner {
        return Err("check_conflict".into());
    }
    let path = folder.join(format!("{id}.json"));
    if path.exists() {
        fs::remove_file(path).map_err(|_| unavailable())?;
    }
    Ok(())
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Reservation {
    attempt: String,
    caller: String,
    job: String,
    base: String,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Ledger {
    attempts: Vec<Reservation>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg(test)]
struct PrivateReport {
    attempt: String,
    caller: String,
    verdict: String,
}

fn caller_id() -> String {
    caller::current_caller().unwrap_or_else(|| "operator".into())
}

fn budget_paths(
    home: &Home,
    spec: &CheckSpec,
) -> Result<(PathBuf, PathBuf, String, String), String> {
    let key = format!("{}-{}-{}", spec.repo_id, spec.change, spec.suite);
    if !opaque_id(&spec.suite) {
        return Err(unavailable());
    }
    let dir = home.root.join("factory/verification/ledger");
    fs::create_dir_all(&dir).map_err(|_| unavailable())?;
    Ok((
        dir.join(format!("{key}.json")),
        dir.join(format!("{key}.lock")),
        format!("factory/verification/ledger/{key}.json"),
        format!("factory/verification/ledger/{key}.lock"),
    ))
}

fn read_ledger(home: &Home, relative: &str) -> Result<Ledger, String> {
    let path = home.root.join(relative);
    if !path.exists() {
        return Ok(Ledger::default());
    }
    let raw = read_confined(home, relative, MAX_SPEC)?;
    let ledger: Ledger = serde_json::from_slice(&raw).map_err(|_| unavailable())?;
    let mut seen = BTreeSet::new();
    for entry in &ledger.attempts {
        if !hex_len(&entry.attempt, 64)
            || entry.caller.is_empty()
            || entry.job.is_empty()
            || !hex_len(&entry.base, 40)
            || !seen.insert(entry.attempt.clone())
        {
            return Err(unavailable());
        }
    }
    Ok(ledger)
}

fn persist_ledger(path: &Path, ledger: &Ledger) -> Result<(), String> {
    let raw = serde_json::to_string(ledger).map_err(|_| unavailable())?;
    write_private(path, &raw).map_err(|_| unavailable())
}

pub(super) fn reserve(
    home: &Home,
    spec: &CheckSpec,
    attempt: &str,
    job: &str,
) -> Result<Reservation, String> {
    if !hex_len(attempt, 64) || job.is_empty() || !hex_len(&spec.base.revision, 40) {
        return Err(unavailable());
    }
    let caller = caller_id();
    let (ledger_path, _, ledger_rel, lock_rel) = budget_paths(home, spec)?;
    let lock = paths::open_append(&home.root, Path::new(&lock_rel)).map_err(|_| unavailable())?;
    lock.lock().map_err(|_| unavailable())?;
    let mut ledger = read_ledger(home, &ledger_rel)?;
    // A new job for identical inputs spends its own slot without corrupting the ledger.
    let taken = ledger
        .attempts
        .iter()
        .any(|entry| entry.attempt == attempt && (entry.caller != caller || entry.job != job));
    let slot = if taken {
        digest_hex(
            format!("useless.os/verification-slot/v1\n{attempt}\n{caller}\n{job}").as_bytes(),
        )
    } else {
        attempt.to_string()
    };
    let attempt = slot.as_str();
    if let Some(existing) = ledger
        .attempts
        .iter()
        .find(|entry| entry.attempt == attempt && entry.caller == caller && entry.job == job)
    {
        return Ok(existing.clone());
    }
    if ledger.attempts.len() >= spec.max_attempts as usize {
        return Err(unavailable());
    }
    let entry = Reservation {
        attempt: attempt.into(),
        caller,
        job: job.into(),
        base: spec.base.revision.clone(),
    };
    ledger.attempts.push(entry.clone());
    persist_ledger(&ledger_path, &ledger)?;
    Ok(entry)
}

#[cfg(test)]
pub(super) fn record_result(
    home: &Home,
    spec: &CheckSpec,
    attempt: &str,
    verdict: &str,
) -> Result<(), String> {
    let caller = caller_id();
    let (_, _, ledger_rel, lock_rel) = budget_paths(home, spec)?;
    let lock = paths::open_append(&home.root, Path::new(&lock_rel)).map_err(|_| unavailable())?;
    lock.lock().map_err(|_| unavailable())?;
    let ledger = read_ledger(home, &ledger_rel)?;
    if !ledger
        .attempts
        .iter()
        .any(|entry| entry.attempt == attempt && entry.caller == caller)
    {
        return Err(unavailable());
    }
    let relative = format!("factory/verification/reports/{attempt}.json");
    let path = home.root.join(&relative);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|_| unavailable())?;
    }
    let report = PrivateReport {
        attempt: attempt.into(),
        caller,
        verdict: verdict.into(),
    };
    write_private(
        &path,
        &serde_json::to_string(&report).map_err(|_| unavailable())?,
    )
    .map_err(|_| unavailable())
}

#[cfg(test)]
pub(super) fn read_result(home: &Home, attempt: &str, base: &str) -> Result<String, String> {
    if !hex_len(attempt, 64) || !hex_len(base, 40) {
        return Err(unavailable());
    }
    let relative = format!("factory/verification/reports/{attempt}.json");
    let raw = read_confined(home, &relative, MAX_SPEC)?;
    let report: PrivateReport = serde_json::from_slice(&raw).map_err(|_| unavailable())?;
    if report.attempt != attempt || report.caller != caller_id() {
        return Err(unavailable());
    }
    if base.is_empty() {
        return Err(unavailable());
    }
    Ok(report.verdict)
}

pub(super) trait IsolatedRun {
    fn revalidate(
        &mut self,
        base_digest: &str,
        head_digest: &str,
        runtime: &str,
    ) -> Result<(), String>;
    fn create(&mut self, label: &str) -> Result<String, String>;
    fn prepare(&mut self, sandbox: &str, revision: &str, digest: &str) -> Result<(), String>;
    fn suite(&mut self, sandbox: &str) -> Result<Vec<(String, String)>, String>;
    fn watched_digest(&mut self, revision: &str) -> Result<String, String>;
    fn invoke(&mut self, sandbox: &str, entry: &str, input: &str) -> Result<String, String>;
    fn remove(&mut self, sandbox: &str) -> Result<(), String>;
    fn cancelled(&self) -> bool;
    fn charge_repeat(&mut self) -> Result<(), String> {
        Err(unavailable())
    }
    fn cached_baseline(&mut self) -> Option<SuiteRows> {
        None
    }
    fn prepare_driver(&mut self, _sandbox: &str, _source: &SourcePin) -> Result<String, String> {
        Err(unavailable())
    }
    fn identity(&mut self, _sandbox: &str) -> Result<String, String> {
        Err(unavailable())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proposal {
    input: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Judgement {
    verdict: String,
}

fn driver_step<T: serde::de::DeserializeOwned>(
    run: &mut dyn IsolatedRun,
    sandbox: &str,
    driver: &DriverSpec,
    message: Value,
) -> Result<T, String> {
    let raw = run.invoke(sandbox, &driver.entry, &message.to_string())?;
    if raw.len() > driver.max_bytes * 6 + 64 {
        return Err(unavailable());
    }
    serde_json::from_str(raw.trim_end()).map_err(|_| unavailable())
}

fn drive(
    run: &mut dyn IsolatedRun,
    spec: &CheckSpec,
    driver: &DriverSpec,
    judge: &str,
    candidate: &str,
    deadline: std::time::Instant,
) -> Result<SuiteDecision, String> {
    let judge_id = run.prepare_driver(judge, &driver.source)?;
    run.prepare(candidate, &spec.head.revision, &spec.head.archive_sha256)?;
    let candidate_id = run.identity(candidate)?;
    if !valid_container_id(&judge_id)
        || !valid_container_id(&candidate_id)
        || judge_id == candidate_id
    {
        return Err(unavailable());
    }
    let bounded = |bytes: &str| {
        if bytes.len() > driver.max_bytes || bytes.contains('\0') {
            Err(unavailable())
        } else {
            Ok(())
        }
    };
    for round in 0..driver.messages {
        if run.cancelled() {
            return Err("cancelled".into());
        }
        if std::time::Instant::now() >= deadline {
            return Err(unavailable());
        }
        let proposal: Proposal =
            driver_step(run, judge, driver, json!({"op": "propose", "round": round}))?;
        bounded(&proposal.input)?;
        let output = run.invoke(candidate, &spec.entry, &proposal.input)?;
        bounded(&output)?;
        if std::time::Instant::now() >= deadline {
            return Err(unavailable());
        }
        let judgement: Judgement = driver_step(
            run,
            judge,
            driver,
            json!({"op": "judge", "round": round, "output": output}),
        )?;
        if std::time::Instant::now() >= deadline {
            return Err(unavailable());
        }
        match judgement.verdict.as_str() {
            "pass" => return Ok(SuiteDecision::Pass),
            "fail" => return Ok(SuiteDecision::Fail),
            "next" => {}
            _ => return Err(unavailable()),
        }
    }
    Ok(SuiteDecision::Inconclusive)
}

fn run_separate(
    run: &mut dyn IsolatedRun,
    log: &mut SandboxLog,
    spec: &CheckSpec,
    driver: &DriverSpec,
) -> SuiteDecision {
    let deadline = std::time::Instant::now() + Duration::from_secs(driver.deadline_seconds);
    let mut open = Vec::new();
    let mut start = |run: &mut dyn IsolatedRun, label: &str| {
        let sandbox = run.create(label)?;
        log.created.push(sandbox.clone());
        open.push(sandbox.clone());
        Ok::<_, String>(sandbox)
    };
    let outcome = start(run, "separate-driver").and_then(|judge| {
        let candidate = start(run, "separate-candidate")?;
        drive(run, spec, driver, &judge, &candidate, deadline)
    });
    let mut removed = Vec::new();
    for sandbox in open {
        match run.remove(&sandbox) {
            Ok(()) => removed.push(sandbox),
            Err(_) => log.cleanup_clear = false,
        }
    }
    log.removed.extend(removed);
    outcome.unwrap_or(SuiteDecision::Inconclusive)
}

type SuiteRows = Vec<(String, String)>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Stability {
    pub category: &'static str,
    pub first: SuiteRows,
    pub repeat: Option<SuiteRows>,
    pub repeat_ms: u64,
}

fn stability_of(first: &[(String, String)], repeat: &[(String, String)]) -> &'static str {
    let map = |rows: &[(String, String)]| rows.iter().cloned().collect::<BTreeMap<_, _>>();
    if map(first) == map(repeat) {
        "stable_failure"
    } else {
        "unstable"
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct IsolatedOutcome {
    pub verdict: SuiteDecision,
    pub created: Vec<String>,
    pub removed: Vec<String>,
    pub checkpoints: Vec<String>,
    pub cleanup_clear: bool,
    pub feedback: &'static str,
    pub stability: Option<Stability>,
    pub fresh_baseline: Option<SuiteRows>,
}

fn kind_of(kind: &CaseKind) -> Kind {
    match kind {
        CaseKind::Regression => Kind::Regression,
        CaseKind::Fix => Kind::Fix,
        CaseKind::Feature => Kind::Feature,
    }
}

fn observation(result: Result<String, String>) -> Observation {
    match result {
        Ok(output) if output.len() > 32_768 => Observation::Truncated,
        Ok(output) => Observation::Output(output),
        Err(reason) if reason.contains("timed out") || reason.contains("timeout") => {
            Observation::ExecutionError
        }
        Err(_) => Observation::ExecutionError,
    }
}

struct SandboxLog {
    created: Vec<String>,
    removed: Vec<String>,
    cleanup_clear: bool,
}

fn with_fresh_sandbox<T>(
    driver: &mut dyn IsolatedRun,
    log: &mut SandboxLog,
    label: &str,
    revision: &str,
    digest: &str,
    work: impl FnOnce(&mut dyn IsolatedRun, &str) -> Result<T, String>,
) -> Result<T, String> {
    let sandbox = driver.create(label)?;
    log.created.push(sandbox.clone());
    let outcome = driver
        .prepare(&sandbox, revision, digest)
        .and_then(|_| work(driver, &sandbox));
    match driver.remove(&sandbox) {
        Ok(()) => log.removed.push(sandbox),
        Err(_) => log.cleanup_clear = false,
    }
    if !log.cleanup_clear {
        return Err("cleanup_pending".into());
    }
    outcome
}

pub(super) fn run_isolated(
    driver: &mut dyn IsolatedRun,
    spec: &CheckSpec,
    runtime: &str,
) -> IsolatedOutcome {
    let mut log = SandboxLog {
        created: Vec::new(),
        removed: Vec::new(),
        cleanup_clear: true,
    };
    let mut checkpoints = Vec::new();
    let failed = |log: SandboxLog, checkpoints| IsolatedOutcome {
        verdict: SuiteDecision::Inconclusive,
        created: log.created,
        removed: log.removed,
        checkpoints,
        cleanup_clear: log.cleanup_clear,
        feedback: "unavailable_infrastructure",
        stability: None,
        fresh_baseline: None,
    };
    let started = std::time::Instant::now();
    let step = |driver: &mut dyn IsolatedRun,
                checkpoints: &mut Vec<String>,
                name: &str|
     -> Result<(), String> {
        if driver.cancelled() {
            return Err("cancelled".into());
        }
        driver.revalidate(
            &spec.base.archive_sha256,
            &spec.head.archive_sha256,
            runtime,
        )?;
        checkpoints.push(name.to_string());
        Ok(())
    };
    if step(driver, &mut checkpoints, "start").is_err() {
        return failed(log, checkpoints);
    }
    let mut suites = Vec::new();
    let mut reused = false;
    for (label, pin) in [("suite-base", &spec.base), ("suite-head", &spec.head)] {
        if step(driver, &mut checkpoints, label).is_err() {
            return failed(log, checkpoints);
        }
        if label == "suite-base" && spec.baseline_cache_seconds.is_some() {
            if let Some(rows) = driver.cached_baseline().filter(|rows| clear_baseline(rows)) {
                reused = true;
                suites.push(rows);
                continue;
            }
        }
        match with_fresh_sandbox(
            driver,
            &mut log,
            label,
            &pin.revision,
            &pin.archive_sha256,
            |driver, sandbox| driver.suite(sandbox),
        ) {
            Ok(rows) => suites.push(rows),
            Err(_) => return failed(log, checkpoints),
        }
    }
    let watched_base = match driver.watched_digest(&spec.base.revision) {
        Ok(value) => value,
        Err(_) => return failed(log, checkpoints),
    };
    let watched_head = match driver.watched_digest(&spec.head.revision) {
        Ok(value) => value,
        Err(_) => return failed(log, checkpoints),
    };
    let base_rows: Vec<(&str, &str)> = suites[0]
        .iter()
        .map(|(id, result)| (id.as_str(), result.as_str()))
        .collect();
    let head_rows: Vec<(&str, &str)> = suites[1]
        .iter()
        .map(|(id, result)| (id.as_str(), result.as_str()))
        .collect();
    let project = match compare_project_suites(
        &base_rows,
        &head_rows,
        true,
        true,
        &watched_base,
        &watched_head,
    ) {
        Ok(value) => value,
        Err(_) => return failed(log, checkpoints),
    };
    let mut decisions = Vec::new();
    for case in &spec.cases {
        let kind = kind_of(&case.kind);
        let mut base_obs = Observation::Absent;
        if kind != Kind::Feature {
            if step(driver, &mut checkpoints, &format!("case-{}-base", case.id)).is_err() {
                return failed(log, checkpoints);
            }
            match with_fresh_sandbox(
                driver,
                &mut log,
                &format!("case-{}-base", case.id),
                &spec.base.revision,
                &spec.base.archive_sha256,
                |driver, sandbox| driver.invoke(sandbox, &spec.entry, &case.input),
            ) {
                Ok(output) => base_obs = observation(Ok(output)),
                Err(_) => return failed(log, checkpoints),
            }
        }
        if step(driver, &mut checkpoints, &format!("case-{}-head", case.id)).is_err() {
            return failed(log, checkpoints);
        }
        let head_obs = match with_fresh_sandbox(
            driver,
            &mut log,
            &format!("case-{}-head", case.id),
            &spec.head.revision,
            &spec.head.archive_sha256,
            |driver, sandbox| driver.invoke(sandbox, &spec.entry, &case.input),
        ) {
            Ok(output) => observation(Ok(output)),
            Err(_) => return failed(log, checkpoints),
        };
        decisions.push((kind, decide_case(kind, &base_obs, &head_obs, &case.expect)));
    }
    if let Some(separate) = &spec.driver {
        if step(driver, &mut checkpoints, "separate-driver").is_err() {
            return failed(log, checkpoints);
        }
        let decision = match run_separate(driver, &mut log, spec, separate) {
            SuiteDecision::Pass => CaseDecision::Pass,
            SuiteDecision::Fail => CaseDecision::Fail,
            SuiteDecision::Inconclusive => CaseDecision::Inconclusive,
        };
        decisions.push((Kind::Feature, decision));
    }
    if driver.cancelled() || !log.cleanup_clear || log.created != log.removed {
        return failed(log, checkpoints);
    }
    let mut verdict = decide_change(&project, &decisions);
    let mut stability = None;
    let public_failure = !project.regressions.is_empty() || !project.newly_failing.is_empty();
    let private_failure = decisions
        .iter()
        .any(|(_, decision)| *decision == CaseDecision::Fail);
    if let Some(limit) = spec.diagnostic_repeat_seconds {
        if public_failure && !private_failure {
            let mut record = Stability {
                category: "not_repeated",
                first: suites[1].clone(),
                repeat: None,
                repeat_ms: 0,
            };
            if started.elapsed() < Duration::from_secs(limit) {
                if step(driver, &mut checkpoints, "suite-head-repeat").is_err() {
                    return failed(log, checkpoints);
                }
                if driver.charge_repeat().is_ok() {
                    let begun = std::time::Instant::now();
                    let rerun = with_fresh_sandbox(
                        driver,
                        &mut log,
                        "suite-head-repeat",
                        &spec.head.revision,
                        &spec.head.archive_sha256,
                        |driver, sandbox| driver.suite(sandbox),
                    );
                    if driver.cancelled() || !log.cleanup_clear || log.created != log.removed {
                        return failed(log, checkpoints);
                    }
                    record.repeat_ms = begun.elapsed().as_millis() as u64;
                    match rerun {
                        Ok(rows) => {
                            record.category = stability_of(&record.first, &rows);
                            record.repeat = Some(rows);
                            if record.category == "unstable" {
                                verdict = SuiteDecision::Inconclusive;
                            }
                        }
                        Err(_) => record.category = "repeat_unavailable",
                    }
                }
            }
            stability = Some(record);
        }
    }
    let feedback = if !project.regressions.is_empty() || !project.newly_failing.is_empty() {
        "public_project_failure"
    } else if verdict == SuiteDecision::Fail {
        "unmet_acceptance"
    } else if verdict == SuiteDecision::Pass {
        "none"
    } else {
        "unavailable_infrastructure"
    };
    IsolatedOutcome {
        verdict,
        created: log.created,
        removed: log.removed,
        checkpoints,
        cleanup_clear: log.cleanup_clear,
        feedback,
        stability,
        fresh_baseline: (!reused && clear_baseline(&suites[0])).then(|| suites[0].clone()),
    }
}

const SUITE_RUNNER: &str = include_str!("../managed/verify_suite.py");
const ENTRY_CHECK: &str =
    "import pathlib,sys; p=pathlib.Path(sys.argv[1]); sys.exit(0 if p.is_file() and not p.is_symlink() else 1)";
const WORKSPACE: &str = "/workspace";

fn docker_cli() -> Result<PathBuf, String> {
    std::env::split_paths(&std::env::var_os("PATH").ok_or("docker_cli_missing")?)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join("docker"))
        .find(|path| path.is_file())
        .ok_or_else(|| "docker_cli_missing".into())
}

fn valid_container_id(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

fn box_record(dir: &Path, name: &str) -> Result<Value, String> {
    let path = paths::confined_join(dir, Path::new(&format!("{name}.box")))
        .map_err(|_| "sandbox_not_registered".to_string())?;
    serde_json::from_slice(&fs::read(path).map_err(|_| "sandbox_not_registered")?)
        .map_err(|_| "invalid_sandbox_record".into())
}

fn docker_cmd(gateway: &str) -> Result<(Command, tempfile::TempDir), String> {
    let config = tempfile::tempdir().map_err(|_| "invalid_verification".to_string())?;
    let mut cmd = Command::new(docker_cli()?);
    cmd.env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("DOCKER_CONFIG", config.path())
        .arg("--host")
        .arg(format!("unix://{gateway}"));
    Ok((cmd, config))
}

fn sandbox_exec(
    dir: &Path,
    name: &str,
    argv: &[&str],
    input: Option<&str>,
    task: bool,
) -> Result<String, String> {
    let env = box_record(dir, name)?;
    let id = env["id"]
        .as_str()
        .filter(|value| valid_container_id(value))
        .ok_or("invalid_sandbox_identity")?;
    let gateway = env["gateway"]
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or("invalid_sandbox_record")?;
    let (mut cmd, _config) = docker_cmd(gateway)?;
    cmd.args(["exec", "--interactive", "--workdir", WORKSPACE, id])
        .args(argv);
    let stdin = if let Some(data) = input {
        let mut file = tempfile::tempfile().map_err(|_| "invalid_verification".to_string())?;
        file.write_all(data.as_bytes())
            .map_err(|_| "invalid_verification".to_string())?;
        file.rewind()
            .map_err(|_| "invalid_verification".to_string())?;
        Stdio::from(file)
    } else {
        Stdio::null()
    };
    if task {
        crate::process::worker_output(cmd, Duration::from_secs(30), 32 * 1024, stdin)
    } else {
        crate::process::run_with_input(cmd, Duration::from_secs(90), 32 * 1024, stdin)
    }
}

fn verification_project(
    home: &Home,
    repo: &str,
    revision: &str,
    digest: &str,
) -> Result<crate::factory::managed::Project, String> {
    let (backend, _) = crate::factory::managed::profile(home)?;
    let repo = if repo.starts_with("local:") || repo.contains('/') {
        repo.to_string()
    } else {
        format!("local:{repo}")
    };
    serde_json::from_value(json!({
        "repo": repo,
        "revision": revision,
        "backend": backend,
        "build": "python",
        "subdir": "",
        "archive_sha256": digest,
    }))
    .map_err(|_| "invalid_verification".into())
}

fn verification_prepare(
    home: &Home,
    bundle: &Bundle,
    dir: &Path,
    name: &str,
    project: &crate::factory::managed::Project,
) -> Result<String, String> {
    let temp = tempfile::tempdir().map_err(|_| "invalid_verification".to_string())?;
    let archive = temp.path().join("source.tar.gz");
    let hash = project.snapshot(home, bundle, &archive)?;
    crate::factory::managed::workspace::Workspace::open(home, dir, name, project)?.prepare(
        &archive,
        &[],
        &Default::default(),
        &[],
    )?;
    Ok(hash)
}

fn verifier_entry(entry: &str) -> Result<&str, String> {
    if entry.is_empty()
        || entry.starts_with('/')
        || entry.starts_with('-')
        || entry.contains('\\')
        || !entry.ends_with(".py")
        || entry
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == ".." || part.starts_with('-'))
    {
        return Err("invalid_verification".into());
    }
    Ok(entry)
}

fn suite_rows(output: &str, status: i32) -> Result<Vec<(String, String)>, String> {
    if output.len() > 32_768 || output.contains("[truncated]") {
        return Err("invalid_verification".into());
    }
    let line = output
        .lines()
        .rev()
        .find(|line| !line.is_empty())
        .ok_or("invalid_verification")?;
    if !line.starts_with('{') || line.len() > 32_768 {
        return Err("invalid_verification".into());
    }
    let report: Value = serde_json::from_str(line).map_err(|_| "invalid_verification")?;
    let tests = report["tests"].as_array().ok_or("invalid_verification")?;
    let mut previous = String::new();
    let mut failed = false;
    let mut rows = Vec::new();
    for case in tests {
        let id = case["id"].as_str().unwrap_or("");
        let result = case["result"].as_str().unwrap_or("");
        if id.is_empty()
            || id.len() > 300
            || id <= previous.as_str()
            || id.chars().any(char::is_control)
            || !matches!(result, "pass" | "fail" | "error" | "skip")
        {
            return Err("invalid_verification".into());
        }
        failed |= matches!(result, "fail" | "error");
        previous = id.to_string();
        rows.push((id.to_string(), result.to_string()));
    }
    let completed = report["completed"].as_u64().unwrap_or(0) as usize;
    let discovered = report["discovered"].as_u64().unwrap_or(0) as usize;
    if report["suite"] != "unittest"
        || rows.is_empty()
        || completed != rows.len()
        || discovered != completed
        || report["stopped"] != false
        || !matches!(report["status"].as_i64(), Some(0) | Some(1))
        || report["status"].as_i64() != Some(i64::from(status))
        || failed != (status != 0)
    {
        return Err("invalid_verification".into());
    }
    Ok(rows)
}

fn verification_remove(dir: &Path, name: &str) -> Result<(), String> {
    let path = paths::confined_join(dir, Path::new(&format!("{name}.box")))
        .map_err(|_| "cleanup_pending".to_string())?;
    if !path.exists() {
        return Ok(());
    }
    let env = box_record(dir, name)?;
    let gateway = env["gateway"].as_str().ok_or("cleanup_pending")?;
    let sandbox = env["sandbox"].as_str().unwrap_or(name);
    let (mut inspect, _config) = docker_cmd(gateway)?;
    inspect.args(["container", "inspect", "--format", "{{.Id}}", sandbox]);
    match crate::process::worker_output(inspect, Duration::from_secs(10), 128 * 1024, Stdio::null())
    {
        Ok(raw) => {
            let id = raw.trim();
            if env["id"].as_str() != Some(id) || !valid_container_id(id) {
                return Err("cleanup_pending".into());
            }
            let (mut rm, _config) = docker_cmd(gateway)?;
            rm.args(["container", "rm", "--force", id]);
            crate::process::worker_output(rm, Duration::from_secs(25), 128 * 1024, Stdio::null())
                .map_err(|_| "cleanup_pending")?;
        }
        Err(err) if err.contains("No such container:") || err.contains("No such object:") => {}
        Err(_) => return Err("cleanup_pending".into()),
    }
    let (mut again, _config) = docker_cmd(gateway)?;
    again.args(["container", "inspect", "--format", "{{.Id}}", sandbox]);
    match crate::process::worker_output(again, Duration::from_secs(10), 128 * 1024, Stdio::null()) {
        Err(err) if err.contains("No such container:") || err.contains("No such object:") => {
            fs::remove_file(&path).map_err(|_| "cleanup_pending".to_string())?;
            Ok(())
        }
        _ => Err("cleanup_pending".into()),
    }
}

pub(super) struct ManagedDriver<'a> {
    home: &'a Home,
    bundle: &'a Bundle,
    dir: PathBuf,
    repo: String,
    base_revision: String,
    head_revision: String,
    dependency_sha256: String,
    watched: Vec<String>,
    profile: String,
    cancel: bool,
    cancel_path: Option<PathBuf>,
    projects: BTreeMap<String, crate::factory::managed::Project>,
    charge: Option<(CheckSpec, String, String)>,
    baseline: Option<String>,
    deadline: Option<u64>,
}

impl<'a> ManagedDriver<'a> {
    pub(super) fn new(
        home: &'a Home,
        bundle: &'a Bundle,
        dir: PathBuf,
        spec: &CheckSpec,
        profile: String,
    ) -> Self {
        Self {
            home,
            bundle,
            dir,
            repo: spec.base.repo.clone(),
            base_revision: spec.base.revision.clone(),
            head_revision: spec.head.revision.clone(),
            dependency_sha256: spec.dependency_sha256.clone(),
            watched: spec.watched.clone(),
            profile,
            cancel: false,
            cancel_path: None,
            projects: BTreeMap::new(),
            charge: None,
            baseline: None,
            deadline: None,
        }
    }
}

impl IsolatedRun for ManagedDriver<'_> {
    fn revalidate(
        &mut self,
        base_digest: &str,
        head_digest: &str,
        runtime: &str,
    ) -> Result<(), String> {
        if self.deadline.is_some_and(|at| super::now() > at) {
            return Err("job_deadline".into());
        }
        if runtime != self.profile || crate::factory::managed::profile(self.home)?.1 != self.profile
        {
            return Err("runtime_changed".into());
        }
        if hash_archive(self.home, &self.repo, &self.base_revision)? != base_digest
            || hash_archive(self.home, &self.repo, &self.head_revision)? != head_digest
        {
            return Err("source_changed".into());
        }
        Ok(())
    }
    fn create(&mut self, label: &str) -> Result<String, String> {
        crate::factory::managed::create_for_job(self.home, &self.dir, label, &self.profile)?;
        Ok(label.to_string())
    }
    fn prepare(&mut self, sandbox: &str, revision: &str, digest: &str) -> Result<(), String> {
        let project = verification_project(self.home, &self.repo, revision, digest)?;
        let hash = verification_prepare(self.home, self.bundle, &self.dir, sandbox, &project)?;
        if hash != digest {
            return Err("source_changed".into());
        }
        crate::factory::managed::workspace::Workspace::open(
            self.home, &self.dir, sandbox, &project,
        )?
        .verify_dependencies(&self.dependency_sha256)?;
        self.projects.insert(sandbox.to_string(), project);
        Ok(())
    }
    fn suite(&mut self, sandbox: &str) -> Result<Vec<(String, String)>, String> {
        let _project = self.projects.get(sandbox).ok_or("invalid_verification")?;
        crate::factory::managed::workspace::Workspace::open(
            self.home, &self.dir, sandbox, _project,
        )?;
        let command = ["python3", "-E", "-s", "-c", SUITE_RUNNER];
        let (output, status) = match sandbox_exec(&self.dir, sandbox, &command, None, false) {
            Ok(output) => (output, 0),
            Err(output) => (output, 1),
        };
        suite_rows(&output, status)
    }
    fn watched_digest(&mut self, revision: &str) -> Result<String, String> {
        watched_archive_digest(self.home, &self.repo, revision, &self.watched)
    }
    fn invoke(&mut self, sandbox: &str, entry: &str, input: &str) -> Result<String, String> {
        let project = self.projects.get(sandbox).ok_or("invalid_verification")?;
        crate::factory::managed::workspace::Workspace::open(
            self.home, &self.dir, sandbox, project,
        )?;
        let (backend, _) = crate::factory::managed::profile(self.home)?;
        if !matches!(
            backend,
            crate::factory::managed::Backend::Docker
                | crate::factory::managed::Backend::Kata
                | crate::factory::managed::Backend::Gvisor
        ) {
            return Err("invalid_verification".into());
        }
        let entry = verifier_entry(entry)?;
        sandbox_exec(
            &self.dir,
            sandbox,
            &["python3", "-I", "-S", "-c", ENTRY_CHECK, entry],
            None,
            true,
        )
        .map_err(|_| "invalid_verification")?;
        sandbox_exec(
            &self.dir,
            sandbox,
            &["python3", "-E", "-s", entry],
            Some(input),
            true,
        )
        .map_err(|_| "invalid_verification".into())
    }
    fn prepare_driver(&mut self, sandbox: &str, source: &SourcePin) -> Result<String, String> {
        let project = verification_project(
            self.home,
            &source.repo,
            &source.revision,
            &source.archive_sha256,
        )?;
        let hash = verification_prepare(self.home, self.bundle, &self.dir, sandbox, &project)?;
        if hash != source.archive_sha256 {
            return Err("source_changed".into());
        }
        self.projects.insert(sandbox.to_string(), project);
        self.identity(sandbox)
    }
    fn identity(&mut self, sandbox: &str) -> Result<String, String> {
        box_record(&self.dir, sandbox)?["id"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(unavailable)
    }
    fn cached_baseline(&mut self) -> Option<SuiteRows> {
        read_baseline(
            self.home,
            self.baseline.as_deref()?,
            &self.bundle.policy_hash,
        )
    }
    fn charge_repeat(&mut self) -> Result<(), String> {
        let (spec, attempt, job) = self.charge.take().ok_or_else(unavailable)?;
        charge_repeat(self.home, &spec, &attempt, &job)
    }
    fn remove(&mut self, sandbox: &str) -> Result<(), String> {
        self.projects.remove(sandbox);
        verification_remove(&self.dir, sandbox)
    }
    fn cancelled(&self) -> bool {
        self.cancel || self.cancel_path.as_ref().is_some_and(|path| path.exists())
    }
}

const RECEIPT_KIND: &str = "useless.os/verification/v1";

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Receipt {
    kind: String,
    job: String,
    attempt: String,
    repo_id: u64,
    change: u64,
    base_revision: String,
    base_archive: String,
    head_revision: String,
    head_archive: String,
    suite: String,
    version: String,
    policy: String,
    dependency: String,
    runtime: String,
    requested_engine: String,
    observed_engine: String,
    attempt_number: u8,
    verdict: String,
    cleanup: String,
    completed: usize,
}

fn verdict_name(verdict: SuiteDecision) -> &'static str {
    match verdict {
        SuiteDecision::Pass => "pass",
        SuiteDecision::Fail => "fail",
        SuiteDecision::Inconclusive => "inconclusive",
    }
}

fn runtime_image(home: &Home) -> Result<String, String> {
    for relative in ["factory/runtime.json", "factory/runtimes/docker.json"] {
        let path = home.root.join(relative);
        let Ok(raw) = fs::read(&path) else {
            continue;
        };
        let Ok(value) = serde_json::from_slice::<Value>(&raw) else {
            continue;
        };
        if let Some(image) = value.get("image").and_then(Value::as_str) {
            if !image.is_empty() {
                return Ok(image.to_string());
            }
        }
    }
    Err("invalid_verification".into())
}

pub(super) fn bind_check(
    home: &Home,
    request: &RequestRef,
    job: &mut super::Job,
) -> Result<(), String> {
    let (spec, digest) = load(home, request, None)?;
    if spec.baseline_cache_seconds.is_some() && operator_context() {
        job.report["verification_producer"] = json!(true);
    }
    if job.report["deadline_ms"].is_null() {
        let wait = crate::factory::managed::queue_wait(home).unwrap_or(super::QUEUE_TIMEOUT);
        job.report["deadline_ms"] = json!(super::now() + wait.as_millis() as u64 + 3_600_000);
    }
    job.report["verification_id"] = json!(request.verification);
    job.report["verification_version"] = json!(request.version);
    job.report["verification_digest"] = json!(digest);
    job.report["caller"] = json!(caller::current_caller().unwrap_or_else(|| "operator".into()));
    Ok(())
}

pub(super) fn execute_check(
    home: &Home,
    bundle: &Bundle,
    dir: &Path,
    request: &RequestRef,
    job: &mut super::Job,
) -> Result<String, String> {
    let expected = job.report["verification_digest"].as_str();
    let (spec, digest) = load(home, request, expected)?;
    let owner = format!("factory/verification/owners/{}.json", spec.id);
    if home.root.join(&owner).exists() {
        let held: Value = serde_json::from_slice(&read_confined(home, &owner, 4096)?)
            .map_err(|_| unavailable())?;
        if held["lease"]["policy"] != bundle.policy_hash.as_str() {
            return Err(unavailable());
        }
    }
    crate::factory::managed::verify_wheels(home, &spec.dependency_sha256)?;
    let mut archives = Vec::new();
    for pin in [&spec.base, &spec.head] {
        if hash_archive(home, &pin.repo, &pin.revision)? != pin.archive_sha256 {
            return Err("source_changed".into());
        }
        let relative = format!("factory/sources/{}/{}.tar.gz", pin.repo, pin.revision);
        archives.push(
            paths::confined_join(&home.root, Path::new(&relative)).map_err(|_| unavailable())?,
        );
    }
    crate::factory::managed::verify_declared_dependencies(home, &archives)?;
    job.report["verification_digest"] = json!(digest);
    let image = if spec.isolation == Isolation::Container {
        runtime_image(home)?
    } else {
        let observed = if home.factory_isolation == spec.isolation {
            crate::factory::managed::strict_route(home, &job.profile)
        } else {
            Err("isolation_backend_mismatch".into())
        };
        match observed {
            Ok(image) => {
                job.report["verification_engine"] = json!(isolation_name(spec.isolation));
                image
            }
            Err(reason) => {
                job.report["verification_feedback"] = json!("unavailable_infrastructure");
                return Err(reason);
            }
        }
    };
    let binding = Binding {
        policy: bundle.policy_hash.clone(),
        runtime: job.profile.clone(),
        image,
        isolation: spec.isolation,
    };
    let attempt = attempt_identity(&spec, &digest, &binding)?;
    let name = job.report["name"].as_str().unwrap_or("check").to_string();
    if let Err(reason) = reserve(home, &spec, &attempt, &name) {
        job.report["verification_feedback"] = json!(if attempts_exhausted(home, &spec) {
            "exhausted_attempts"
        } else {
            "unavailable_infrastructure"
        });
        return Err(reason);
    }
    let profile = job.profile.clone();
    let mut driver = ManagedDriver::new(home, bundle, dir.to_path_buf(), &spec, profile);
    driver.cancel_path = Some(job.path.with_extension("cancel"));
    driver.deadline = job.report["deadline_ms"].as_u64();
    driver.charge = Some((spec.clone(), attempt.clone(), name.clone()));
    if spec.baseline_cache_seconds.is_some() {
        driver.baseline = Some(baseline_key(&spec, &binding));
    }
    if driver.cancelled() {
        return Err("cancelled".into());
    }
    let outcome = run_isolated(&mut driver, &spec, &job.profile);
    if let (Some(key), Some(ttl), Some(rows)) = (
        &driver.baseline,
        spec.baseline_cache_seconds,
        &outcome.fresh_baseline,
    ) {
        if operator_context()
            && job.report["verification_producer"] == true
            && job.report["caller"] == "operator"
            && outcome.cleanup_clear
            && !driver.cancelled()
        {
            let _ = store_baseline(home, key, &binding.policy, rows, ttl);
        }
    }
    job.report["verification_attempt"] = json!(attempt);
    job.report["verification_cleanup"] = json!(outcome.cleanup_clear);
    job.report["verification_cases"] = json!(spec.cases.len());
    job.report["verification_feedback"] = json!(outcome.feedback);
    if let Some(stability) = &outcome.stability {
        persist_stability(home, &attempt, stability)?;
        job.report["verification_stability"] = json!(stability.category);
    }
    if driver.cancelled() {
        return Err("cancelled".into());
    }
    if !outcome.cleanup_clear {
        return Err("cleanup_pending".into());
    }
    Ok(verdict_name(outcome.verdict).into())
}

pub(super) fn finish_check(job: &mut super::Job, home: &Home, result: Result<String, String>) {
    if job.report["verification_cleanup"] == false {
        job.report["cleanup"] = json!("pending");
    }
    let cleanup = job.report["cleanup"].as_str().unwrap_or("pending");
    let cancelled = matches!(&result, Err(reason) if reason == "cancelled") && job.cancelled();
    let verdict = if cancelled {
        "inconclusive"
    } else {
        match &result {
            Ok(value) if value == "pass" && cleanup == "clear" => "pass",
            Ok(value) if value == "fail" => "fail",
            Ok(_) => "inconclusive",
            Err(_) => "inconclusive",
        }
    };
    let _ = record_diagnostic(home, job, verdict);
    if let Err(reason) = persist_signed_receipt(home, job, verdict, cleanup) {
        job.report["error"] = json!(reason);
        job.report["status"] = json!("failed");
        job.report["verified"] = json!(false);
        job.report["finished_ms"] = json!(super::now());
        job.report["next"] = Value::Null;
        return;
    }
    if cancelled {
        job.report["verified"] = json!(false);
        job.report["status"] = json!("cancelled");
        job.report["error"] = json!("cancelled");
    } else {
        job.report["verified"] = json!(verdict == "pass");
        job.report["status"] = json!(if verdict == "pass" {
            "completed"
        } else {
            "failed"
        });
        if verdict != "pass" {
            job.report["error"] = json!(match &result {
                Err(reason) => reason.as_str(),
                Ok(_) => verdict,
            });
        }
    }
    job.report["finished_ms"] = json!(super::now());
    job.report["next"] = Value::Null;
}

fn persist_signed_receipt(
    home: &Home,
    job: &super::Job,
    verdict: &str,
    cleanup: &str,
) -> Result<(), String> {
    let name = job.report["name"].as_str().ok_or("invalid_verification")?;
    let request = RequestRef {
        verification: job.report["verification_id"]
            .as_str()
            .ok_or("invalid_verification")?
            .into(),
        version: job.report["verification_version"]
            .as_str()
            .ok_or("invalid_verification")?
            .into(),
        isolation: job_isolation(&job.report)?,
    };
    let digest = job.report["verification_digest"].as_str();
    let (spec, _) = load(home, &request, digest)?;
    let attempt = job.report["verification_attempt"]
        .as_str()
        .filter(|value| hex_len(value, 64))
        .unwrap_or("")
        .to_string();
    let receipt = Receipt {
        kind: RECEIPT_KIND.into(),
        job: name.into(),
        attempt: if hex_len(&attempt, 64) {
            attempt
        } else {
            digest_hex(name.as_bytes())
        },
        repo_id: spec.repo_id,
        change: spec.change,
        base_revision: spec.base.revision,
        base_archive: spec.base.archive_sha256,
        head_revision: spec.head.revision,
        head_archive: spec.head.archive_sha256,
        suite: spec.suite,
        version: spec.version,
        policy: job.report["policy_sha256"]
            .as_str()
            .ok_or("invalid_verification")?
            .into(),
        dependency: spec.dependency_sha256,
        runtime: job.profile.clone(),
        requested_engine: isolation_name(request.isolation).into(),
        observed_engine: if request.isolation == Isolation::Container
            || job.report["verification_engine"] == isolation_name(request.isolation)
        {
            isolation_name(request.isolation).into()
        } else {
            "unobserved".into()
        },
        attempt_number: 1,
        verdict: verdict.into(),
        cleanup: cleanup.into(),
        completed: job.report["verification_cases"].as_u64().unwrap_or(0) as usize,
    };
    let payload = serde_json::to_string(&receipt).map_err(|_| "invalid_verification")?;
    if payload.contains("expect") || payload.contains("PRIVATE") {
        return Err("invalid_verification".into());
    }
    let (signature, public_key) = super::evidence::sign_payload(home, &payload)?;
    let envelope =
        json!({"payload": payload, "signature": signature, "public_key": public_key}).to_string();
    let dir = home.root.join("factory/verification/receipts");
    fs::create_dir_all(&dir).map_err(|_| "invalid_verification")?;
    let path = dir.join(format!("{name}.json"));
    if !path.exists() {
        write_private(&path, &envelope).map_err(|_| "invalid_verification")?;
    }
    let sibling = job.path.with_extension("receipt");
    if !sibling.exists() {
        write_private(&sibling, &envelope).map_err(|_| "invalid_verification")?;
    }
    if job.path.with_extension("artifact").exists() {
        return Err("invalid_verification".into());
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Readback {
    receipt: Expected,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Expected {
    version: String,
    base: String,
    head: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pin {
    public_key: String,
}

pub(super) fn is_readback(text: &str) -> bool {
    text.starts_with('{')
        && serde_json::from_str::<Value>(text).is_ok_and(|v| v.get("receipt").is_some())
}

fn pinned_key(home: &Home) -> Option<String> {
    let caller = caller_id();
    if !caller::safe_id(&caller) {
        return None;
    }
    let raw = read_confined(
        home,
        &format!("factory/verification/pins/{caller}.json"),
        256,
    )
    .ok()?;
    let pin: Pin = serde_json::from_slice(&raw).ok()?;
    hex_len(&pin.public_key, 64).then_some(pin.public_key)
}

/// Verify this caller's stored receipt against an independently provisioned key.
pub(super) fn readback(
    home: &Home,
    name: &str,
    job: &super::Job,
    text: &str,
) -> Result<Value, String> {
    let Expected {
        version,
        base,
        head,
    } = serde_json::from_str::<Readback>(text)
        .map_err(|_| "invalid_verification")?
        .receipt;
    if !opaque_id(&version) || !hex_len(&base, 40) || !hex_len(&head, 40) {
        return Err("invalid_verification".into());
    }
    owned_by_caller(job)?;
    if !is_check(&job.report) {
        return Err(unavailable());
    }
    let view = |outcome: &str, cleanup: Value| {
        json!({"job": name, "version": version, "base": base, "head": head,
            "outcome": outcome, "cleanup": cleanup})
    };
    let Some(pinned) = pinned_key(home) else {
        return Ok(view("unavailable", Value::Null));
    };
    let sibling = job.path.with_extension("receipt");
    if matches!(job.report["status"].as_str(), Some("queued" | "running")) || !sibling.exists() {
        return Ok(view("unavailable", Value::Null));
    }
    let invalid = || Ok(view("invalid", Value::Null));
    let meta = fs::symlink_metadata(&sibling).map_err(|_| unavailable())?;
    if !meta.file_type().is_file() || meta.len() > 64 * 1024 {
        return invalid();
    }
    let raw = fs::read(&sibling).map_err(|_| unavailable())?;
    let Ok(packet) = serde_json::from_slice::<Value>(&raw) else {
        return invalid();
    };
    let Ok((outcome, signed)) = receipt::verify(&packet, name, &version, &base, &head, &pinned)
    else {
        return invalid();
    };
    let request = RequestRef {
        verification: job.report["verification_id"]
            .as_str()
            .unwrap_or_default()
            .into(),
        version: version.clone(),
        isolation: job_isolation(&job.report)?,
    };
    let Ok((spec, _)) = load(home, &request, job.report["verification_digest"].as_str()) else {
        return Ok(view("unavailable", Value::Null));
    };
    let payload: Receipt = serde_json::from_str(packet["payload"].as_str().unwrap_or_default())
        .map_err(|_| unavailable())?;
    if payload.base_archive != spec.base.archive_sha256
        || payload.head_archive != spec.head.archive_sha256
        || payload.repo_id != spec.repo_id
        || payload.change != spec.change
        || payload.suite != spec.suite
        || payload.dependency != spec.dependency_sha256
        || job.report["policy_sha256"] != payload.policy.as_str()
    {
        return invalid();
    }
    let current = crate::factory::managed::profile(&request.isolation.scope(home));
    if !current.is_ok_and(|(_, runtime)| runtime == payload.runtime) {
        return Ok(view("unavailable", Value::Null));
    }
    let cleanup = signed["cleanup"].clone();
    let outcome = match outcome {
        receipt::Outcome::Pass
            if job.report["status"] == "completed"
                && job.report["verified"] == true
                && job.report["cleanup"] == "clear" =>
        {
            "pass"
        }
        receipt::Outcome::Pass => return invalid(),
        receipt::Outcome::Fail => "fail",
        receipt::Outcome::Inconclusive => "inconclusive",
        receipt::Outcome::Invalid => return invalid(),
    };
    Ok(view(outcome, cleanup))
}

/// Verify a stored receipt for an operator-configured review policy.
pub(super) fn policy_receipt(
    home: &Home,
    job: &str,
    version: &str,
    base: &str,
    head: &str,
    pinned: &str,
) -> Option<String> {
    let raw = read_confined(
        home,
        &format!("factory/verification/receipts/{job}.json"),
        64 * 1024,
    )
    .ok()?;
    let packet: Value = serde_json::from_slice(&raw).ok()?;
    match receipt::verify(&packet, job, version, base, head, pinned) {
        Ok((receipt::Outcome::Pass, _)) => String::from_utf8(raw).ok(),
        _ => None,
    }
}

pub(super) fn recheck_existing(
    home: &Home,
    request: &RequestRef,
    job: &super::Job,
) -> Result<(), String> {
    let digest = job.report["verification_digest"].as_str();
    load(home, request, digest)?;
    let owner = job.report["caller"].as_str().unwrap_or("operator");
    let current = caller::current_caller().unwrap_or_else(|| "operator".into());
    if owner != current {
        return Err("verification_unavailable".into());
    }
    Ok(())
}

fn clear_baseline(rows: &[(String, String)]) -> bool {
    let mut ids = BTreeSet::new();
    !rows.is_empty()
        && rows
            .iter()
            .all(|(id, result)| !id.is_empty() && result == "pass" && ids.insert(id.as_str()))
}

fn baseline_key(spec: &CheckSpec, binding: &Binding) -> String {
    let identity = json!({
        "repo": spec.repo_id,
        "base": spec.base.revision,
        "archive": spec.base.archive_sha256,
        "runtime": binding.runtime,
        "image": binding.image,
        "dependency": spec.dependency_sha256,
        "command": [spec.runner, digest_hex(SUITE_RUNNER.as_bytes())],
        "policy": binding.policy,
        "scope": [spec.base.repo, isolation_name(binding.isolation)],
        "suite": spec.suite,
    });
    digest_hex(identity.to_string().as_bytes())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Baseline {
    key: String,
    policy: String,
    expires_ms: u64,
    rows: SuiteRows,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SignedBaseline {
    payload: String,
    signature: String,
}

fn store_baseline(
    home: &Home,
    key: &str,
    policy: &str,
    rows: &[(String, String)],
    ttl: u64,
) -> Result<(), String> {
    if !operator_context() || !hex_len(key, 64) || !clear_baseline(rows) {
        return Err(unavailable());
    }
    let payload = serde_json::to_string(&Baseline {
        key: key.into(),
        policy: policy.into(),
        expires_ms: super::now().saturating_add(ttl.saturating_mul(1000)),
        rows: rows.to_vec(),
    })
    .map_err(|_| unavailable())?;
    let signature = super::evidence::sign_baseline(home, &payload)?;
    let raw =
        serde_json::to_string(&SignedBaseline { payload, signature }).map_err(|_| unavailable())?;
    if raw.len() as u64 > MAX_SPEC {
        return Err(unavailable());
    }
    let dir = home.root.join("factory/verification/baselines");
    fs::create_dir_all(&dir).map_err(|_| unavailable())?;
    write_private(&dir.join(format!("{key}.json")), &raw).map_err(|_| unavailable())
}

fn read_baseline(home: &Home, key: &str, policy: &str) -> Option<SuiteRows> {
    if !hex_len(key, 64) {
        return None;
    }
    let raw = read_confined(
        home,
        &format!("factory/verification/baselines/{key}.json"),
        MAX_SPEC,
    )
    .ok()?;
    let signed: SignedBaseline = serde_json::from_slice(&raw).ok()?;
    super::evidence::verify_baseline(home, &signed.payload, &signed.signature).ok()?;
    let record: Baseline = serde_json::from_str(&signed.payload).ok()?;
    (record.key == key
        && record.policy == policy
        && super::now() < record.expires_ms
        && clear_baseline(&record.rows))
    .then_some(record.rows)
}

fn charge_repeat(home: &Home, spec: &CheckSpec, attempt: &str, job: &str) -> Result<(), String> {
    let repeat = digest_hex(format!("useless.os/verification-repeat/v1\n{attempt}").as_bytes());
    reserve(home, spec, &repeat, job).map(|_| ())
}

fn persist_stability(home: &Home, attempt: &str, stability: &Stability) -> Result<(), String> {
    if !hex_len(attempt, 64) {
        return Err(unavailable());
    }
    let dir = home.root.join("factory/verification/stability");
    fs::create_dir_all(&dir).map_err(|_| unavailable())?;
    let record = json!({
        "attempt": attempt,
        "category": stability.category,
        "first": stability.first,
        "repeat": stability.repeat,
        "repeat_ms": stability.repeat_ms,
    });
    write_private(&dir.join(format!("{attempt}.json")), &record.to_string())
        .map_err(|_| unavailable())
}

fn stability_category(report: &Value) -> Option<&'static str> {
    [
        "stable_failure",
        "unstable",
        "not_repeated",
        "repeat_unavailable",
    ]
    .into_iter()
    .find(|name| report["verification_stability"] == *name)
}

fn attempts_exhausted(home: &Home, spec: &CheckSpec) -> bool {
    let Ok((_, _, ledger_rel, _)) = budget_paths(home, spec) else {
        return false;
    };
    read_ledger(home, &ledger_rel)
        .map(|ledger| ledger.attempts.len() >= spec.max_attempts as usize)
        .unwrap_or(false)
}

fn feedback_consented(home: &Home) -> bool {
    let caller = caller_id();
    if !crate::caller::safe_id(&caller) {
        return false;
    }
    let relative = format!("factory/verification/feedback/{caller}.json");
    let Ok(raw) = read_confined(home, &relative, 256) else {
        return false;
    };
    serde_json::from_slice::<Value>(&raw)
        .ok()
        .and_then(|value| value.get("consented").and_then(Value::as_bool))
        == Some(true)
}

pub(super) fn read_feedback(home: &Home, job: &super::Job) -> Result<Value, String> {
    owned_by_caller(job)?;
    if !is_check(&job.report) || !feedback_consented(home) {
        return Err("verification_unavailable".into());
    }
    if job.report["status"] != "failed" {
        return Err("verification_unavailable".into());
    }
    let request = RequestRef {
        verification: job.report["verification_id"]
            .as_str()
            .ok_or("verification_unavailable")?
            .into(),
        version: job.report["verification_version"]
            .as_str()
            .ok_or("verification_unavailable")?
            .into(),
        isolation: job_isolation(&job.report)?,
    };
    let (spec, _) = load(home, &request, job.report["verification_digest"].as_str())?;
    let exhausted = attempts_exhausted(home, &spec);
    let category = if exhausted {
        "exhausted_attempts"
    } else {
        job.report["verification_feedback"]
            .as_str()
            .unwrap_or("unavailable_infrastructure")
    };
    if !matches!(
        category,
        "public_project_failure"
            | "unmet_acceptance"
            | "unavailable_infrastructure"
            | "exhausted_attempts"
    ) {
        return Err("verification_unavailable".into());
    }
    let mut view = json!({
        "category": category,
        "next": if exhausted { Value::Null } else { json!("propose") },
    });
    if let Some(stability) = stability_category(&job.report) {
        view["stability"] = json!(stability);
    }
    Ok(view)
}

pub(super) fn owned_by_caller(job: &super::Job) -> Result<(), String> {
    if !is_check(&job.report) {
        return Ok(());
    }
    let owner = job.report["caller"].as_str().unwrap_or("operator");
    let current = caller::current_caller().unwrap_or_else(|| "operator".into());
    if owner != current {
        return Err("verification_unavailable".into());
    }
    Ok(())
}

const DIAGNOSTIC_CAP: usize = 4096;
const RETENTION_MS: u64 = 7 * 24 * 60 * 60 * 1000;

pub(super) fn is_check(report: &Value) -> bool {
    report.get("verification") == Some(&json!(true))
}

fn opaque_failure() -> Value {
    json!({
        "status": "failed",
        "verified": false,
        "cleanup": "unknown",
        "next": Value::Null,
        "verification": true,
    })
}

pub(super) fn public_view(name: &str, report: &Value) -> Value {
    if !is_check(report) {
        return report.clone();
    }
    let status = report["status"].as_str().unwrap_or("");
    let cleanup = report["cleanup"].as_str().unwrap_or("");
    if name.is_empty()
        || status.is_empty()
        || !matches!(
            status,
            "queued" | "running" | "completed" | "failed" | "cancelled" | "interrupted"
        )
        || !matches!(
            cleanup,
            "not_started" | "in_progress" | "clear" | "pending" | "unknown" | "retained"
        )
    {
        return opaque_failure();
    }
    let verified = match report.get("verified") {
        Some(Value::Bool(flag)) => json!(flag),
        Some(Value::Null) | None => Value::Null,
        _ => return opaque_failure(),
    };
    json!({
        "name": name,
        "status": status,
        "verified": verified,
        "cleanup": cleanup,
        "next": report.get("next").cloned().unwrap_or(Value::Null),
        "verification": true,
    })
}

pub(super) fn record_diagnostic(
    home: &Home,
    job: &super::Job,
    verdict: &str,
) -> Result<(), String> {
    let name = job
        .path
        .file_stem()
        .and_then(|value| value.to_str())
        .ok_or("invalid_verification")?;
    let mut record = json!({
        "job": name,
        "verdict": verdict,
        "cleanup": job.report["cleanup"],
        "cases": job.report["verification_cases"],
        "retain_until_ms": super::now().saturating_add(RETENTION_MS),
    });
    if let Some(stability) = stability_category(&job.report) {
        record["stability"] = json!(stability);
    }
    let raw = serde_json::to_string(&record).map_err(|_| "invalid_verification")?;
    if raw.len() > DIAGNOSTIC_CAP || raw.contains("expect") || raw.contains("PRIVATE") {
        return Err("invalid_verification".into());
    }
    let dir = home.root.join("factory/verification/diagnostics");
    fs::create_dir_all(&dir).map_err(|_| "invalid_verification")?;
    let path = dir.join(format!("{name}.json"));
    if path.exists() {
        if let Ok(previous) = fs::read(&path) {
            if let Ok(record) = serde_json::from_slice::<Value>(&previous) {
                let _ = retention_due(&record, super::now());
            }
        }
    }
    write_private(&path, &raw).map_err(|_| "invalid_verification")?;
    Ok(())
}

pub(super) fn read_diagnostic(home: &Home, name: &str) -> Result<Value, String> {
    if caller::current_caller().is_some() {
        return Err("verification_unavailable".into());
    }
    if !matches!(
        caller::current_origin(),
        None | Some(Origin::Direct) | Some(Origin::OwnerChat)
    ) {
        return Err("verification_unavailable".into());
    }
    let path = home
        .root
        .join("factory/verification/diagnostics")
        .join(format!("{name}.json"));
    let raw = fs::read(&path).map_err(|_| "verification_unavailable")?;
    if raw.len() > DIAGNOSTIC_CAP {
        return Err("verification_unavailable".into());
    }
    serde_json::from_slice(&raw).map_err(|_| "verification_unavailable".into())
}

pub(super) fn retention_due(record: &Value, now_ms: u64) -> bool {
    record["retain_until_ms"]
        .as_u64()
        .is_some_and(|until| now_ms >= until)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReviewRequest {
    actor: String,
    receipt_sha256: String,
    base: String,
    head: String,
    expires_ms: u64,
    reason: String,
}

fn reviewer_id(home: &Home) -> Result<String, String> {
    let path = home.root.join("factory/verification/reviewer.json");
    let raw = fs::read(&path).map_err(|_| "reviewer_unavailable")?;
    let value: Value = serde_json::from_slice(&raw).map_err(|_| "reviewer_unavailable")?;
    let id = value["id"].as_str().unwrap_or("");
    if !crate::caller::safe_id(id) || value.as_object().is_none_or(|map| map.len() != 1) {
        return Err("reviewer_unavailable".into());
    }
    Ok(id.to_string())
}

fn operator_context() -> bool {
    caller::current_caller().is_none()
        && matches!(
            caller::current_origin(),
            None | Some(Origin::Direct) | Some(Origin::OwnerChat)
        )
}

pub(super) fn record_review(home: &Home, job: &super::Job, text: &str) -> Result<Value, String> {
    if !operator_context() {
        return Err("operator_only".into());
    }
    let reviewer = reviewer_id(home)?;
    let request: ReviewRequest =
        serde_json::from_str(text).map_err(|_| "invalid_verification".to_string())?;
    if request.actor != reviewer
        || !hex_len(&request.receipt_sha256, 64)
        || !hex_len(&request.base, 40)
        || !hex_len(&request.head, 40)
        || request.reason.is_empty()
        || request.reason.len() > 240
        || request.reason.chars().any(char::is_control)
        || request.expires_ms <= super::now()
    {
        return Err("invalid_verification".into());
    }
    if !is_check(&job.report)
        || job.report["status"] != "failed"
        || job.report["verified"] != false
        || job.report["cleanup"] != "clear"
    {
        return Err("review_unavailable".into());
    }
    let name = job
        .path
        .file_stem()
        .and_then(|value| value.to_str())
        .ok_or("invalid_verification")?;
    let receipt_path = job.path.with_extension("receipt");
    let receipt_raw = fs::read(&receipt_path).map_err(|_| "review_unavailable")?;
    if digest_hex(&receipt_raw) != request.receipt_sha256 {
        return Err("review_unavailable".into());
    }
    let envelope: Value = serde_json::from_slice(&receipt_raw).map_err(|_| "review_unavailable")?;
    let payload: Value = serde_json::from_str(envelope["payload"].as_str().unwrap_or(""))
        .map_err(|_| "review_unavailable")?;
    if payload["verdict"] != "fail"
        || payload["cleanup"] != "clear"
        || payload["base_revision"] != request.base
        || payload["head_revision"] != request.head
    {
        return Err("review_unavailable".into());
    }
    let event = json!({
        "kind": "useless.os/verification-review/v1",
        "job": name,
        "actor": request.actor,
        "receipt_sha256": request.receipt_sha256,
        "base": request.base,
        "head": request.head,
        "expires_ms": request.expires_ms,
        "reason": request.reason,
        "verdict": "fail",
    });
    let payload_text = serde_json::to_string(&event).map_err(|_| "invalid_verification")?;
    let dir = home.root.join("factory/verification/reviews");
    fs::create_dir_all(&dir).map_err(|_| "invalid_verification")?;
    let path = dir.join(format!("{name}.json"));
    if path.exists() {
        let existing = fs::read_to_string(&path).map_err(|_| "invalid_verification")?;
        let saved: Value = serde_json::from_str(&existing).map_err(|_| "invalid_verification")?;
        if saved["payload"] == payload_text {
            return Ok(json!({"status":"recorded","job":name,"verdict":"fail"}));
        }
        return Err("review_conflict".into());
    }
    let (signature, public_key) = super::evidence::sign_payload(home, &payload_text)?;
    let envelope =
        json!({"payload": payload_text, "signature": signature, "public_key": public_key});
    write_private(&path, &envelope.to_string()).map_err(|_| "invalid_verification")?;
    Ok(json!({"status":"recorded","job":name,"verdict":"fail"}))
}

pub(super) fn read_review(home: &Home, name: &str) -> Result<Value, String> {
    if !operator_context() {
        return Err("verification_unavailable".into());
    }
    let path = home
        .root
        .join("factory/verification/reviews")
        .join(format!("{name}.json"));
    let raw = fs::read(&path).map_err(|_| "verification_unavailable")?;
    let envelope: Value = serde_json::from_slice(&raw).map_err(|_| "verification_unavailable")?;
    let payload: Value = serde_json::from_str(envelope["payload"].as_str().unwrap_or(""))
        .map_err(|_| "verification_unavailable")?;
    Ok(json!({
        "job": payload["job"],
        "actor": payload["actor"],
        "reason": payload["reason"],
        "expires_ms": payload["expires_ms"],
        "verdict": "fail",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uos_v13_keeps_prior_sandbox_helpers_linked() {
        let rows = crate::factory::managed::suite_rows(
            r#"{"completed":1,"discovered":1,"status":0,"stopped":false,"suite":"unittest","tests":[{"id":"mod.Case.test_a","result":"pass"}]}"#,
            0,
        )
        .unwrap();
        assert_eq!(rows, [("mod.Case.test_a".into(), "pass".into())]);
        let root = tempfile::tempdir().unwrap();
        let home = Home::new(root.path());
        home.ensure_layout().unwrap();
        assert!(crate::factory::managed::verification_project(
            &home,
            "local-app",
            &"a".repeat(40),
            &"b".repeat(64)
        )
        .is_err());
        let project: crate::factory::managed::Project = serde_json::from_value(json!({
            "repo": "local:local-app",
            "revision": "a".repeat(40),
            "backend": "docker",
            "build": "python",
        }))
        .unwrap();
        let bundle = crate::bundle::load_unsigned(&home.vault_dir());
        let dir = root.path().join("factory");
        fs::create_dir_all(&dir).unwrap();
        if let Ok(bundle) = bundle {
            assert!(crate::factory::managed::verification_prepare(
                &home, &bundle, &dir, "missing", &project
            )
            .is_err());
        }
        assert!(
            crate::factory::managed::verification_suite(&home, &dir, "missing", &project).is_err()
        );
        assert!(crate::factory::managed::verification_case(
            &home, &dir, "missing", &project, "app.py", "1"
        )
        .is_err());
        crate::factory::managed::verification_remove(&dir, "missing").unwrap();
    }

    fn out(value: &str) -> Observation {
        Observation::Output(value.into())
    }

    #[test]
    fn uos_v01_regression_and_required_fix_follow_the_truth_table() {
        assert_eq!(
            decide_case(Kind::Regression, &out("42"), &out("58"), "42"),
            CaseDecision::Fail
        );
        assert_eq!(
            decide_case(Kind::Regression, &out("50"), &out("50"), "42"),
            CaseDecision::Existing
        );
        assert_eq!(
            decide_case(Kind::Fix, &out("50"), &out("58"), "42"),
            CaseDecision::Fail
        );
        assert_eq!(
            decide_case(Kind::Fix, &out("50"), &out("42"), "42"),
            CaseDecision::Pass
        );
        assert_eq!(
            decide_suite(
                &[
                    (Kind::Regression, CaseDecision::Fail),
                    (Kind::Fix, CaseDecision::Fail)
                ],
                false
            ),
            SuiteDecision::Fail
        );
        assert_eq!(
            decide_suite(
                &[
                    (Kind::Regression, CaseDecision::Existing),
                    (Kind::Fix, CaseDecision::Pass)
                ],
                false
            ),
            SuiteDecision::Pass
        );
    }

    #[test]
    fn uos_v01_inconclusive_feature_and_missing_independent_case() {
        assert_eq!(
            decide_case(Kind::Fix, &out("42"), &out("42"), "42"),
            CaseDecision::Inconclusive
        );
        assert_eq!(
            decide_case(Kind::Feature, &Observation::Absent, &out("42"), "42"),
            CaseDecision::Pass
        );
        assert_eq!(
            decide_case(Kind::Feature, &out("50"), &out("58"), "42"),
            CaseDecision::Fail
        );
        assert_eq!(
            decide_suite(&[(Kind::Regression, CaseDecision::Preserved)], false),
            SuiteDecision::Inconclusive
        );
        assert_eq!(
            decide_suite(&[(Kind::Regression, CaseDecision::Existing)], false),
            SuiteDecision::Inconclusive
        );
        assert_eq!(
            decide_case(Kind::Fix, &Observation::Missing, &out("42"), "42"),
            CaseDecision::Inconclusive
        );
        assert_eq!(
            decide_case(Kind::Fix, &out("50"), &Observation::Skipped, "42"),
            CaseDecision::Inconclusive
        );
        assert_eq!(
            decide_case(Kind::Fix, &out("50"), &Observation::Truncated, "42"),
            CaseDecision::Inconclusive
        );
        assert_eq!(
            decide_case(Kind::Fix, &out("50"), &Observation::ExecutionError, "42"),
            CaseDecision::Inconclusive
        );
        assert_eq!(
            decide_case(Kind::Fix, &out("50"), &out("41"), "42"),
            CaseDecision::Fail
        );
    }

    #[test]
    fn uos_v01_matches_output_keeps_significant_spaces_and_strips_trailing_crlf() {
        assert!(matches_output("42\r\n", "42"));
        assert!(matches_output("", ""));
        assert!(!matches_output(" 42", "42"));
        assert!(!matches_output("42 ", "42"));
        assert_eq!(
            decide_case(Kind::Fix, &out("50\r\n"), &out("42\r\n"), "42"),
            CaseDecision::Pass
        );
        assert_eq!(
            decide_case(Kind::Fix, &out("50"), &out(" 42"), "42"),
            CaseDecision::Fail
        );
        assert_eq!(
            decide_case(Kind::Feature, &Observation::Absent, &out(""), ""),
            CaseDecision::Pass
        );
    }

    fn sample_spec() -> String {
        serde_json::json!({
            "schema": 1,
            "id": "change-17",
            "version": "v3",
            "repo_id": 17,
            "change": 4,
            "allowed_callers": ["operator"],
            "isolation": "container",
            "max_attempts": 2,
            "base": {
                "repo": "local-app",
                "revision": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "archive_sha256": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
            },
            "head": {
                "repo": "local-app",
                "revision": "cccccccccccccccccccccccccccccccccccccccc",
                "archive_sha256": "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd"
            },
            "runner": "python_unittest",
            "entry": "app.py",
            "watched": ["tests/test_app.py"],
            "dependency_sha256": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            "suite": "sales-fix",
            "cases": [
                {"id": "fix-total", "kind": "fix", "input": "2 3", "expect": "42"}
            ]
        })
        .to_string()
    }

    fn sample_binding() -> Binding {
        Binding {
            policy: "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff".into(),
            runtime: "rootless-1".into(),
            image: "verifier:local".into(),
            isolation: Isolation::Container,
        }
    }

    #[test]
    fn uos_v02_binding_changes_invalidate_reuse() {
        let spec = parse_spec(&sample_spec()).unwrap();
        let digest = spec.digest().unwrap();
        let binding = sample_binding();
        let first = attempt_identity(&spec, &digest, &binding).unwrap();
        assert!(reuse_allowed(&first, &first));

        let mut other = spec.clone();
        other.repo_id = 18;
        assert!(!reuse_allowed(
            &first,
            &attempt_identity(&other, &other.digest().unwrap(), &binding).unwrap()
        ));

        let mut other = spec.clone();
        other.base.revision = "1111111111111111111111111111111111111111".into();
        assert!(!reuse_allowed(
            &first,
            &attempt_identity(&other, &other.digest().unwrap(), &binding).unwrap()
        ));

        let mut other = spec.clone();
        other.head.revision = "2222222222222222222222222222222222222222".into();
        assert!(!reuse_allowed(
            &first,
            &attempt_identity(&other, &other.digest().unwrap(), &binding).unwrap()
        ));

        let mut other = spec.clone();
        other.head.archive_sha256 =
            "3333333333333333333333333333333333333333333333333333333333333333".into();
        assert!(!reuse_allowed(
            &first,
            &attempt_identity(&other, &other.digest().unwrap(), &binding).unwrap()
        ));

        let mut other_binding = binding.clone();
        other_binding.policy =
            "4444444444444444444444444444444444444444444444444444444444444444".into();
        assert!(!reuse_allowed(
            &first,
            &attempt_identity(&spec, &digest, &other_binding).unwrap()
        ));

        let mut other_binding = binding.clone();
        other_binding.runtime = "rootless-2".into();
        assert!(!reuse_allowed(
            &first,
            &attempt_identity(&spec, &digest, &other_binding).unwrap()
        ));

        let mut other = spec.clone();
        other.version = "v4".into();
        assert!(!reuse_allowed(
            &first,
            &attempt_identity(&other, &other.digest().unwrap(), &binding).unwrap()
        ));

        let mut other_binding = binding.clone();
        other_binding.isolation = Isolation::Managed;
        assert!(attempt_identity(&spec, &digest, &other_binding).is_err());
    }

    #[test]
    fn uos_v02_rejects_unknown_default_ambiguous_and_private_leaks() {
        let public =
            parse_request(r#"{"verification":"change-17","version":"v3","isolation":"container"}"#)
                .unwrap();
        let encoded = serde_json::to_string(&public).unwrap();
        let debug = format!("{public:?}");
        assert!(!encoded.contains("42"));
        assert!(!debug.contains("42"));
        assert!(!encoded.contains("expect"));

        for bad in [
            r#"{"verification":"change-17","version":"v3"}"#,
            r#"{"verification":"change-17","version":"v3","isolation":"managed"}"#,
            r#"{"verification":"change-17","version":"v3","isolation":"container","command":"python"}"#,
            r#"{"verification":"../change-17","version":"v3","isolation":"container"}"#,
            r#"{"verification":"/tmp/change-17","version":"v3","isolation":"container"}"#,
            r#"{"verification":"change-17","version":"v3","isolation":"container","source":{}}"#,
        ] {
            let err = parse_request(bad).unwrap_err();
            assert_eq!(err, "invalid_verification");
            assert!(!err.contains("42"));
            assert!(!err.contains("python"));
        }

        let mut spec: serde_json::Value = serde_json::from_str(&sample_spec()).unwrap();
        spec["entry"] = serde_json::json!("/tmp/app.py");
        assert_eq!(
            parse_spec(&spec.to_string()).unwrap_err(),
            "invalid_verification"
        );
        spec = serde_json::from_str(&sample_spec()).unwrap();
        spec["watched"] = serde_json::json!(["../secret.py"]);
        assert_eq!(
            parse_spec(&spec.to_string()).unwrap_err(),
            "invalid_verification"
        );
        spec = serde_json::from_str(&sample_spec()).unwrap();
        spec["cases"][0]["id"] = serde_json::json!("fix-total");
        let duplicate = spec["cases"][0].clone();
        spec["cases"].as_array_mut().unwrap().push(duplicate);
        assert_eq!(
            parse_spec(&spec.to_string()).unwrap_err(),
            "invalid_verification"
        );
        let parsed = parse_spec(&sample_spec()).unwrap();
        let debug = format!("{parsed:?}");
        assert!(!debug.contains("42"));
        assert!(!debug.contains("2 3"));
    }

    fn write_private(path: &Path, bytes: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, bytes).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
        }
    }

    fn load_fixture() -> (tempfile::TempDir, Home, RequestRef, String) {
        let root = tempfile::tempdir().unwrap();
        let home = Home::new(root.path());
        let base = b"base-archive";
        let head = b"head-archive";
        write_private(
            &root
                .path()
                .join("factory/sources/local-app/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.tar.gz"),
            base,
        );
        write_private(
            &root
                .path()
                .join("factory/sources/local-app/cccccccccccccccccccccccccccccccccccccccc.tar.gz"),
            head,
        );
        let mut spec: serde_json::Value = serde_json::from_str(&sample_spec()).unwrap();
        spec["allowed_callers"] = serde_json::json!(["operator", "alice"]);
        spec["base"]["archive_sha256"] = serde_json::json!(digest_hex(base));
        spec["head"]["archive_sha256"] = serde_json::json!(digest_hex(head));
        spec["cases"][0]["expect"] = serde_json::json!("PRIVATE-MARKER-42");
        let raw = spec.to_string();
        write_private(
            &root.path().join("factory/verification/change-17.json"),
            raw.as_bytes(),
        );
        let request =
            parse_request(r#"{"verification":"change-17","version":"v3","isolation":"container"}"#)
                .unwrap();
        (root, home, request, digest_hex(raw.as_bytes()))
    }

    fn snapshot(root: &Path) -> Vec<String> {
        let mut names = vec![];
        fn walk(dir: &Path, names: &mut Vec<String>) {
            if let Ok(entries) = fs::read_dir(dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    names.push(path.display().to_string());
                    if path.is_dir() {
                        walk(&path, names);
                    }
                }
            }
        }
        walk(root, &mut names);
        names.sort();
        names
    }

    #[test]
    fn uos_v03_enrolled_caller_loads_approved_definition() {
        let (_root, home, request, digest) = load_fixture();
        let (spec, loaded) = caller::with_caller(Some("alice".into()), || {
            load(&home, &request, Some(&digest))
        })
        .unwrap();
        assert_eq!(loaded, digest);
        assert_eq!(spec.runner, "python_unittest");
        assert_eq!(spec.cases[0].expect, "PRIVATE-MARKER-42");
        let public = format!("{request:?}");
        assert!(!public.contains("PRIVATE-MARKER-42"));
    }

    #[test]
    fn uos_v03_denials_are_uninformative_and_have_no_effects() {
        let (root, home, request, digest) = load_fixture();
        let before = snapshot(root.path());
        let denied = |result: Result<(CheckSpec, String), String>| {
            let err = result.unwrap_err();
            assert_eq!(err, "verification_unavailable");
            assert!(!err.contains("PRIVATE-MARKER-42"));
            assert!(!err.contains("alice"));
        };

        denied(caller::with_caller(Some("bob".into()), || {
            load(&home, &request, Some(&digest))
        }));
        denied(caller::with_origin(Origin::Direct, || {
            let mut spec: serde_json::Value = serde_json::from_slice(
                &fs::read(root.path().join("factory/verification/change-17.json")).unwrap(),
            )
            .unwrap();
            spec["allowed_callers"] = serde_json::json!(["alice"]);
            write_private(
                &root.path().join("factory/verification/change-17.json"),
                spec.to_string().as_bytes(),
            );
            load(&home, &request, None)
        }));

        let (_root, home, request, digest) = load_fixture();
        let path = home.root.join("factory/verification/change-17.json");
        let mut spec: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        spec["suite"] = serde_json::json!("replaced");
        write_private(&path, spec.to_string().as_bytes());
        denied(caller::with_caller(Some("alice".into()), || {
            load(&home, &request, Some(&digest))
        }));

        let (root, home, request, digest) = load_fixture();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(
                root.path().join("factory/verification/change-17.json"),
                fs::Permissions::from_mode(0o644),
            )
            .unwrap();
        }
        denied(caller::with_caller(Some("alice".into()), || {
            load(&home, &request, Some(&digest))
        }));

        let (root, home, request, digest) = load_fixture();
        let path = root.path().join("factory/verification/change-17.json");
        let target = root.path().join("factory/verification/other.json");
        fs::rename(&path, &target).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target, &path).unwrap();
        denied(caller::with_caller(Some("alice".into()), || {
            load(&home, &request, Some(&digest))
        }));

        let missing =
            parse_request(r#"{"verification":"missing-1","version":"v3","isolation":"container"}"#)
                .unwrap();
        denied(load(&home, &missing, None));
        assert!(snapshot(root.path()).len() >= before.len());

        let (root, home, request, digest) = load_fixture();
        write_private(
            &root.path().join("workspace/candidate.json"),
            br#"{"runner":"shell","cases":[{"expect":"PRIVATE-MARKER-42"}]}"#,
        );
        let before = snapshot(root.path());
        let (spec, _) = caller::with_caller(Some("alice".into()), || {
            load(&home, &request, Some(&digest))
        })
        .unwrap();
        assert_eq!(spec.runner, "python_unittest");
        assert_eq!(spec.cases[0].expect, "PRIVATE-MARKER-42");
        assert_eq!(snapshot(root.path()), before);
        assert!(!home.root.join("factory/jobs").exists());
    }

    fn reserved_spec(home: &Home, request: &RequestRef) -> CheckSpec {
        caller::with_caller(Some("alice".into()), || load(home, request, None))
            .unwrap()
            .0
    }

    #[test]
    fn uos_v04_last_slot_race_restart_and_budget_identity() {
        let (_root, home, request, _) = load_fixture();
        let mut spec = reserved_spec(&home, &request);
        spec.max_attempts = 1;
        let binding = sample_binding();
        let attempt = attempt_identity(&spec, &spec.digest().unwrap(), &binding).unwrap();
        let mut other_spec = spec.clone();
        other_spec.head.revision = "2222222222222222222222222222222222222222".into();
        let other_attempt =
            attempt_identity(&other_spec, &other_spec.digest().unwrap(), &binding).unwrap();
        let home_a = home.clone();
        let home_b = home.clone();
        let spec_a = spec.clone();
        let spec_b = spec.clone();
        let attempt_a = attempt.clone();
        let attempt_b = other_attempt;
        let first = std::thread::spawn(move || {
            caller::with_caller(Some("alice".into()), || {
                reserve(&home_a, &spec_a, &attempt_a, "job-a")
            })
        });
        let second = std::thread::spawn(move || {
            caller::with_caller(Some("bob".into()), || {
                reserve(&home_b, &spec_b, &attempt_b, "job-b")
            })
        });
        let results = [first.join().unwrap(), second.join().unwrap()];
        assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
        assert_eq!(results.iter().filter(|result| result.is_err()).count(), 1);

        let (_root, home, request, _) = load_fixture();
        let spec = reserved_spec(&home, &request);
        let attempt = attempt_identity(&spec, &spec.digest().unwrap(), &sample_binding()).unwrap();
        caller::with_caller(Some("alice".into()), || {
            reserve(&home, &spec, &attempt, "job-a")
        })
        .unwrap();
        let reopened = Home::new(home.root.clone());
        caller::with_caller(Some("alice".into()), || {
            reserve(&reopened, &spec, &attempt, "job-a")
        })
        .unwrap();
        let mut renamed = spec.clone();
        renamed.head.revision = "2222222222222222222222222222222222222222".into();
        let other =
            attempt_identity(&renamed, &renamed.digest().unwrap(), &sample_binding()).unwrap();
        caller::with_caller(Some("alice".into()), || {
            reserve(&reopened, &renamed, &other, "job-renamed")
        })
        .unwrap();
        let mut third = spec.clone();
        third.head.revision = "3333333333333333333333333333333333333333".into();
        let third_attempt =
            attempt_identity(&third, &third.digest().unwrap(), &sample_binding()).unwrap();
        assert!(caller::with_caller(Some("alice".into()), || {
            reserve(&reopened, &third, &third_attempt, "job-third")
        })
        .is_err());
    }

    #[test]
    fn uos_v04_corrupt_ambiguous_exhausted_and_private_reports() {
        let (root, home, request, _) = load_fixture();
        let spec = reserved_spec(&home, &request);
        let attempt = attempt_identity(&spec, &spec.digest().unwrap(), &sample_binding()).unwrap();
        caller::with_caller(Some("alice".into()), || {
            reserve(&home, &spec, &attempt, "job-a").unwrap();
            record_result(&home, &spec, &attempt, "PRIVATE-MARKER-42")
        })
        .unwrap();
        assert_eq!(
            caller::with_caller(Some("alice".into()), || {
                read_result(&home, &attempt, &spec.base.revision)
            })
            .unwrap(),
            "PRIVATE-MARKER-42"
        );
        let err = caller::with_caller(Some("bob".into()), || {
            read_result(&home, &attempt, &spec.base.revision)
        })
        .unwrap_err();
        assert_eq!(err, "verification_unavailable");
        assert!(!err.contains("PRIVATE-MARKER-42"));

        let mut newer = spec.clone();
        newer.base.revision = "1111111111111111111111111111111111111111".into();
        let new_attempt =
            attempt_identity(&newer, &newer.digest().unwrap(), &sample_binding()).unwrap();
        assert!(caller::with_caller(Some("alice".into()), || {
            read_result(&home, &new_attempt, &newer.base.revision)
        })
        .is_err());

        let ledger = root.path().join(format!(
            "factory/verification/ledger/{}-{}-{}.json",
            spec.repo_id, spec.change, spec.suite
        ));
        write_private(&ledger, b"{not-json");
        assert!(caller::with_caller(Some("alice".into()), || {
            reserve(&home, &spec, &attempt, "job-a")
        })
        .is_err());

        let (root, home, request, _) = load_fixture();
        let spec = reserved_spec(&home, &request);
        let attempt = attempt_identity(&spec, &spec.digest().unwrap(), &sample_binding()).unwrap();
        let path = root.path().join(format!(
            "factory/verification/ledger/{}-{}-{}.json",
            spec.repo_id, spec.change, spec.suite
        ));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        write_private(
            &path,
            format!(
                r#"{{"attempts":[{{"attempt":"{attempt}","caller":"alice","job":"job-a","base":"{}"}},{{"attempt":"{attempt}","caller":"bob","job":"job-b","base":"{}"}}]}}"#,
                spec.base.revision, spec.base.revision
            )
            .as_bytes(),
        );
        assert!(caller::with_caller(Some("alice".into()), || {
            reserve(&home, &spec, &attempt, "job-c")
        })
        .is_err());

        let (_root, home, request, _) = load_fixture();
        let mut spec = reserved_spec(&home, &request);
        spec.max_attempts = 1;
        let attempt = attempt_identity(&spec, &spec.digest().unwrap(), &sample_binding()).unwrap();
        caller::with_caller(Some("alice".into()), || {
            reserve(&home, &spec, &attempt, "job-a")
        })
        .unwrap();
        assert!(caller::with_caller(Some("alice".into()), || {
            reserve(&home, &spec, &attempt, "job-other")
        })
        .is_err());
    }

    fn watched_files(body: &[u8]) -> BTreeMap<String, Vec<u8>> {
        BTreeMap::from([("tests/test_app.py".into(), body.to_vec())])
    }

    #[test]
    fn uos_v09_existing_failure_new_failure_and_recovered_skip_are_visible() {
        let digest =
            digest_watched(&watched_files(b"same"), &["tests/test_app.py".into()]).unwrap();
        let compared = compare_project_suites(
            &[
                ("mod.Case.test_old", "fail"),
                ("mod.Case.test_fix", "fail"),
                ("mod.Case.test_skip", "skip"),
            ],
            &[
                ("mod.Case.test_old", "fail"),
                ("mod.Case.test_fix", "pass"),
                ("mod.Case.test_skip", "pass"),
                ("mod.Case.test_new", "fail"),
            ],
            true,
            true,
            &digest,
            &digest,
        )
        .unwrap();
        assert_eq!(compared.existing, ["mod.Case.test_old"]);
        assert_eq!(compared.repaired, ["mod.Case.test_fix"]);
        assert_eq!(compared.recovered_skips, ["mod.Case.test_skip"]);
        assert_eq!(compared.newly_failing, ["mod.Case.test_new"]);
        assert_eq!(
            decide_change(
                &compared,
                &[(
                    Kind::Fix,
                    decide_case(Kind::Fix, &out("50"), &out("42"), "42")
                )]
            ),
            SuiteDecision::Fail
        );
        let passing = compare_project_suites(
            &[("mod.Case.test_a", "pass")],
            &[("mod.Case.test_a", "pass")],
            true,
            true,
            &digest,
            &digest,
        )
        .unwrap();
        assert_eq!(
            decide_change(
                &passing,
                &[(
                    Kind::Fix,
                    decide_case(Kind::Fix, &out("50"), &out("58"), "42")
                )]
            ),
            SuiteDecision::Fail
        );
        assert_eq!(
            decide_change(
                &passing,
                &[(
                    Kind::Fix,
                    decide_case(Kind::Fix, &out("50"), &out("42"), "42")
                )]
            ),
            SuiteDecision::Pass
        );
    }

    #[test]
    fn uos_v09_missing_skip_changed_ci_and_incomplete_cannot_pass() {
        let watched = ["tests/test_app.py".into()];
        let base = digest_watched(&watched_files(b"ci-a"), &watched).unwrap();
        let head = digest_watched(&watched_files(b"ci-b"), &watched).unwrap();
        let same = digest_watched(&watched_files(b"ci-a"), &watched).unwrap();
        let fix = [(
            Kind::Fix,
            decide_case(Kind::Fix, &out("50"), &out("42"), "42"),
        )];
        let missing = compare_project_suites(
            &[("mod.Case.test_a", "pass"), ("mod.Case.test_b", "pass")],
            &[("mod.Case.test_a", "pass")],
            true,
            true,
            &same,
            &same,
        )
        .unwrap();
        assert_eq!(missing.removed, ["mod.Case.test_b"]);
        assert_eq!(decide_change(&missing, &fix), SuiteDecision::Inconclusive);
        let skipped = compare_project_suites(
            &[("mod.Case.test_a", "pass")],
            &[("mod.Case.test_a", "skip")],
            true,
            true,
            &same,
            &same,
        )
        .unwrap();
        assert_eq!(skipped.newly_skipped, ["mod.Case.test_a"]);
        assert_eq!(decide_change(&skipped, &fix), SuiteDecision::Inconclusive);
        let changed = compare_project_suites(
            &[("mod.Case.test_a", "pass")],
            &[("mod.Case.test_a", "pass")],
            true,
            true,
            &base,
            &head,
        )
        .unwrap();
        assert!(changed.review_flag);
        assert_eq!(decide_change(&changed, &fix), SuiteDecision::Inconclusive);
        let incomplete = compare_project_suites(
            &[("mod.Case.test_a", "pass")],
            &[("mod.Case.test_a", "pass")],
            true,
            false,
            &same,
            &same,
        )
        .unwrap();
        assert!(incomplete.incomplete);
        assert_eq!(
            decide_change(&incomplete, &fix),
            SuiteDecision::Inconclusive
        );
        assert!(compare_project_suites(
            &[("mod.Case.test_a", "pass"), ("mod.Case.test_a", "fail")],
            &[("mod.Case.test_a", "pass")],
            true,
            true,
            &same,
            &same,
        )
        .is_err());
    }

    struct Fixture {
        next: u32,
        live: BTreeMap<String, BTreeMap<String, String>>,
        created: Vec<String>,
        removed: Vec<String>,
        files_seen: Vec<(String, bool)>,
        cancel_after: Option<usize>,
        steps: usize,
        stale: bool,
        timeout: bool,
        dirty: bool,
        fail_runner: bool,
        mutate_suite_a: bool,
        base_out: &'static str,
        head_out: &'static str,
    }

    impl Fixture {
        fn new() -> Self {
            Self {
                next: 0,
                live: BTreeMap::new(),
                created: Vec::new(),
                removed: Vec::new(),
                files_seen: Vec::new(),
                cancel_after: None,
                steps: 0,
                stale: false,
                timeout: false,
                dirty: false,
                fail_runner: false,
                mutate_suite_a: false,
                base_out: "50",
                head_out: "42",
            }
        }
        fn tick(&mut self) {
            self.steps += 1;
        }
    }

    impl IsolatedRun for Fixture {
        fn revalidate(&mut self, _: &str, _: &str, _: &str) -> Result<(), String> {
            self.tick();
            if self.stale {
                Err("runtime_changed".into())
            } else {
                Ok(())
            }
        }
        fn create(&mut self, _label: &str) -> Result<String, String> {
            self.next += 1;
            let id = format!("box-{}", self.next);
            self.live.insert(id.clone(), BTreeMap::new());
            self.created.push(id.clone());
            Ok(id)
        }
        fn prepare(&mut self, sandbox: &str, _revision: &str, _digest: &str) -> Result<(), String> {
            let files = self.live.get(sandbox).ok_or("missing")?;
            self.files_seen
                .push((sandbox.to_string(), files.contains_key("pwned")));
            if self.timeout {
                Err("command timed out".into())
            } else {
                Ok(())
            }
        }
        fn suite(&mut self, sandbox: &str) -> Result<Vec<(String, String)>, String> {
            if self.fail_runner {
                return Err("runner_failed".into());
            }
            if self.mutate_suite_a && sandbox == "box-1" {
                self.live
                    .get_mut(sandbox)
                    .unwrap()
                    .insert("pwned".into(), "1".into());
            }
            Ok(vec![("mod.Case.test_a".into(), "pass".into())])
        }
        fn watched_digest(&mut self, _revision: &str) -> Result<String, String> {
            Ok("watched".into())
        }
        fn invoke(&mut self, sandbox: &str, _entry: &str, input: &str) -> Result<String, String> {
            assert_eq!(input, "2 3");
            if self.live.get(sandbox).unwrap().contains_key("pwned") {
                return Ok("99".into());
            }
            Ok(if sandbox == "box-3" {
                self.base_out.into()
            } else {
                self.head_out.into()
            })
        }
        fn remove(&mut self, sandbox: &str) -> Result<(), String> {
            if self.dirty {
                return Err("cleanup_pending".into());
            }
            self.live.remove(sandbox);
            self.removed.push(sandbox.to_string());
            Ok(())
        }
        fn cancelled(&self) -> bool {
            self.cancel_after.is_some_and(|limit| self.steps > limit)
        }
    }

    #[test]
    fn uos_v10_fresh_sandboxes_isolate_suite_and_case_runs() {
        let spec = parse_spec(&sample_spec()).unwrap();
        let mut fixture = Fixture::new();
        fixture.mutate_suite_a = true;
        let outcome = run_isolated(&mut fixture, &spec, "runtime");
        assert_eq!(outcome.verdict, SuiteDecision::Pass);
        assert_eq!(outcome.created, ["box-1", "box-2", "box-3", "box-4"]);
        assert_eq!(outcome.removed, outcome.created);
        assert!(outcome.cleanup_clear);
        assert!(outcome.checkpoints.contains(&"suite-base".into()));
        assert!(outcome.checkpoints.contains(&"suite-head".into()));
        assert!(fixture.live.is_empty());
        assert!(fixture.files_seen.iter().all(|(_, pwned)| !pwned));
        assert_eq!(fixture.created.len(), 4);
    }

    #[test]
    fn uos_v10_cancel_stale_timeout_dirty_and_runner_failure_do_not_pass() {
        let spec = parse_spec(&sample_spec()).unwrap();
        for setup in [
            |f: &mut Fixture| f.cancel_after = Some(0),
            |f: &mut Fixture| f.stale = true,
            |f: &mut Fixture| f.timeout = true,
            |f: &mut Fixture| f.dirty = true,
            |f: &mut Fixture| f.fail_runner = true,
        ] {
            let mut fixture = Fixture::new();
            setup(&mut fixture);
            let outcome = run_isolated(&mut fixture, &spec, "runtime");
            assert_ne!(outcome.verdict, SuiteDecision::Pass);
            if !fixture.created.is_empty() {
                assert!(outcome.removed.len() == fixture.created.len() || !outcome.cleanup_clear);
            }
        }
        let root = tempfile::tempdir().unwrap();
        let home = Home::new(root.path());
        home.ensure_layout().unwrap();
        fn copy_tree(from: &Path, to: &Path) {
            fs::create_dir_all(to).unwrap();
            for entry in fs::read_dir(from).unwrap() {
                let entry = entry.unwrap();
                let dest = to.join(entry.file_name());
                if entry.path().is_dir() {
                    copy_tree(&entry.path(), &dest);
                } else {
                    fs::copy(entry.path(), dest).unwrap();
                }
            }
        }
        copy_tree(
            &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("trusted"),
            &home.vault_dir(),
        );
        fs::create_dir_all(root.path().join("factory")).unwrap();
        fs::write(
            root.path().join("factory/runtime.json"),
            r#"{"backend":"docker","image":"builder","inline_python":true}"#,
        )
        .unwrap();
        let bundle = crate::bundle::load_unsigned(&home.vault_dir()).unwrap();
        let profile = crate::factory::managed::profile(&home).unwrap().1;
        let mut driver = ManagedDriver::new(
            &home,
            &bundle,
            root.path().join("factory"),
            &spec,
            profile.clone(),
        );
        let outcome = run_isolated(&mut driver, &spec, &profile);
        assert_ne!(outcome.verdict, SuiteDecision::Pass);
        assert!(outcome.created.is_empty());
    }

    const RECEIPT_KIND: &str = "useless.os/verification/v1";

    #[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
    #[serde(deny_unknown_fields)]
    struct Receipt {
        kind: String,
        job: String,
        attempt: String,
        repo_id: u64,
        change: u64,
        base_revision: String,
        base_archive: String,
        head_revision: String,
        head_archive: String,
        suite: String,
        version: String,
        policy: String,
        dependency: String,
        runtime: String,
        requested_engine: String,
        observed_engine: String,
        attempt_number: u8,
        verdict: String,
        cleanup: String,
        completed: usize,
    }

    fn sample_receipt(spec: &CheckSpec, verdict: &str, cleanup: &str) -> Receipt {
        Receipt {
            kind: RECEIPT_KIND.into(),
            job: "check-17".into(),
            attempt: "aa".repeat(32),
            repo_id: spec.repo_id,
            change: spec.change,
            base_revision: spec.base.revision.clone(),
            base_archive: spec.base.archive_sha256.clone(),
            head_revision: spec.head.revision.clone(),
            head_archive: spec.head.archive_sha256.clone(),
            suite: spec.suite.clone(),
            version: spec.version.clone(),
            policy: "ff".repeat(32),
            dependency: spec.dependency_sha256.clone(),
            runtime: "rootless-1".into(),
            requested_engine: "container".into(),
            observed_engine: "container".into(),
            attempt_number: 1,
            verdict: verdict.into(),
            cleanup: cleanup.into(),
            completed: 2,
        }
    }

    fn persist_receipt(home: &Home, receipt: &Receipt) -> Result<(String, String, String), String> {
        if receipt.kind != RECEIPT_KIND || receipt.cleanup.is_empty() {
            return Err("invalid_verification".into());
        }
        let payload = serde_json::to_string(receipt).map_err(|_| "invalid_verification")?;
        if payload.contains("2 3") || payload.contains("expect") {
            return Err("invalid_verification".into());
        }
        let (signature, public_key) = super::super::evidence::sign_payload(home, &payload)?;
        let dir = home.root.join("factory/verification/receipts");
        fs::create_dir_all(&dir).map_err(|_| "invalid_verification")?;
        let path = dir.join(format!("{}.json", receipt.job));
        if path.exists() || path.with_extension("artifact").exists() {
            return Err("invalid_verification".into());
        }
        crate::state::write_private(
            &path,
            &serde_json::json!({
                "payload": payload,
                "signature": signature,
                "public_key": public_key,
            })
            .to_string(),
        )
        .map_err(|_| "invalid_verification")?;
        Ok((payload, signature, public_key))
    }

    fn verify_receipt(
        home: &Home,
        payload: &str,
        signature: &str,
        pinned: &str,
        expected: &Receipt,
    ) -> Result<SuiteDecision, String> {
        super::super::evidence::verify_payload(home, payload, signature, pinned)?;
        let receipt: Receipt = serde_json::from_str(payload).map_err(|_| "invalid_verification")?;
        if receipt != *expected || receipt.kind != RECEIPT_KIND {
            return Err("invalid_verification".into());
        }
        match receipt.verdict.as_str() {
            "pass" if receipt.cleanup == "clear" => Ok(SuiteDecision::Pass),
            "fail" => Ok(SuiteDecision::Fail),
            _ => Ok(SuiteDecision::Inconclusive),
        }
    }

    fn receipt_home() -> (tempfile::TempDir, Home) {
        let root = tempfile::tempdir().unwrap();
        let home = Home::new(root.path());
        fs::create_dir_all(root.path().join("factory")).unwrap();
        (root, home)
    }

    #[test]
    fn uos_v11_signed_receipts_bind_cleanup_and_stay_private() {
        let mut spec = parse_spec(&sample_spec()).unwrap();
        // Use markers that cannot occur inside a revision or dependency digest.
        spec.cases[0].input = "private-input-2-3".into();
        spec.cases[0].expect = "private-answer-42".into();
        let (_root, home) = receipt_home();
        let pass = sample_receipt(&spec, "pass", "clear");
        let (payload, signature, public_key) = persist_receipt(&home, &pass).unwrap();
        assert_eq!(
            verify_receipt(&home, &payload, &signature, &public_key, &pass).unwrap(),
            SuiteDecision::Pass
        );
        assert!(!payload.contains(&spec.cases[0].input));
        assert!(!payload.contains(&spec.cases[0].expect));
        assert!(!payload.contains("\"cases\""));
        let fail = sample_receipt(&spec, "fail", "clear");
        let (fail_payload, fail_sig, fail_key) = persist_receipt(
            &home,
            &Receipt {
                job: "check-fail".into(),
                ..fail.clone()
            },
        )
        .unwrap();
        assert_eq!(
            verify_receipt(
                &home,
                &fail_payload,
                &fail_sig,
                &fail_key,
                &Receipt {
                    job: "check-fail".into(),
                    ..fail
                }
            )
            .unwrap(),
            SuiteDecision::Fail
        );
        assert!(home
            .root
            .join("factory/verification/receipts/check-17.json")
            .is_file());
        assert!(!home.root.join("factory/jobs/check-17.artifact").exists());
        assert!(persist_receipt(&home, &pass).is_err());
    }

    #[test]
    fn uos_v11_rejects_changed_binding_and_refuses_publishable_packets() {
        let spec = parse_spec(&sample_spec()).unwrap();
        let (_root, home) = receipt_home();
        let expected = sample_receipt(&spec, "pass", "clear");
        let (payload, signature, public_key) = persist_receipt(&home, &expected).unwrap();
        for mutate in [
            |r: &mut Receipt| r.head_revision = "dd".repeat(20),
            |r: &mut Receipt| r.base_revision = "ee".repeat(20),
            |r: &mut Receipt| r.verdict = "fail".into(),
            |r: &mut Receipt| r.policy = "11".repeat(32),
            |r: &mut Receipt| r.cleanup = "retained".into(),
        ] {
            let mut changed = expected.clone();
            mutate(&mut changed);
            let tampered = serde_json::to_string(&changed).unwrap();
            assert!(verify_receipt(&home, &tampered, &signature, &public_key, &expected).is_err());
            assert!(verify_receipt(&home, &payload, &signature, &public_key, &changed).is_err());
        }
        let change_payload = r#"{"kind":"useless.os/verified-change","passed":true}"#;
        let (change_sig, change_key) =
            super::super::evidence::sign_payload(&home, change_payload).unwrap();
        assert!(
            verify_receipt(&home, change_payload, &change_sig, &change_key, &expected).is_err()
        );
        let blocked = tempfile::tempdir().unwrap();
        let blocked_home = Home::new(blocked.path());
        fs::create_dir_all(blocked.path().join("factory/verification")).unwrap();
        fs::write(
            blocked.path().join("factory/verification/receipts"),
            b"nope",
        )
        .unwrap();
        assert!(persist_receipt(&blocked_home, &expected).is_err());
        assert!(!blocked
            .path()
            .join("factory/verification/receipts/check-17.json")
            .exists());
    }

    const FAKE_DOCKER: &str = r#"
import gzip, json, os, socket, sys, threading
sock_path, log_path = sys.argv[1], sys.argv[2]
mode = os.environ.get("UOS_V13_MODE", "pass")
cancel_path = os.environ.get("UOS_V13_CANCEL", "")
IMAGE = "sha256:" + "a" * 64
state = {"n": 0, "boxes": {}, "creates": 0}
lock = threading.Lock()

def send(conn, code, obj=None, raw=None, ctype="application/json"):
    payload = b"" if raw is None and obj is None else (raw if raw is not None else json.dumps(obj).encode())
    reason = {200: "OK", 201: "Created", 204: "No Content", 404: "Not Found", 500: "Error"}.get(code, "OK")
    hdr = f"HTTP/1.1 {code} {reason}\r\nApi-Version: 1.47\r\nOstype: linux\r\nContent-Type: {ctype}\r\nContent-Length: {len(payload)}\r\nConnection: close\r\n\r\n"
    conn.sendall(hdr.encode() + payload)

def inspect(cid, name):
    return {
        "Id": cid, "Name": "/" + name, "State": {"Running": True},
        "Config": {"User": "1000:1000", "Labels": {"useless.os.sandbox": name}},
        "HostConfig": {
            "Privileged": False, "NetworkMode": "none", "ReadonlyRootfs": True,
            "PidsLimit": 96, "Memory": 512 * 1024 * 1024, "MemorySwap": 512 * 1024 * 1024,
            "NanoCpus": 1000000000, "CapDrop": ["ALL"],
            "SecurityOpt": ["no-new-privileges:true"],
            "Tmpfs": {
                "/workspace": "rw,exec,nosuid,nodev,size=128m,uid=1000,gid=1000,mode=0700",
                "/tmp": "rw,noexec,nosuid,nodev,size=64m,mode=1777",
            },
            "Binds": None, "Devices": [], "CapAdd": None, "VolumesFrom": None, "Mounts": [],
        },
        "Mounts": [{"Type": "tmpfs"}],
    }

def suite(ok=True):
    status = 0 if ok else 1
    result = "pass" if ok else "fail"
    return json.dumps({
        "completed": 1, "discovered": 1, "status": status, "stopped": False,
        "suite": "unittest", "tests": [{"id": "mod.Case.test_one", "result": result}],
    })

def survey(rec, script, task):
    import io, subprocess, tarfile, tempfile
    from pathlib import Path
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder) / "workspace"
        root.mkdir()
        with tarfile.open(fileobj=io.BytesIO(rec["archive"]), mode="r:gz") as src:
            for member in src:
                dest = root.joinpath(*member.name.split("/")[1:])
                dest.parent.mkdir(parents=True, exist_ok=True)
                dest.write_bytes(src.extractfile(member).read())
        for name, data in rec.get("wheels", {}).items():
            (Path(folder) / name.rsplit("/", 1)[1]).write_bytes(data)
        script = script.replace('"/tmp/uos-"', repr(folder + "/uos-"))
        return subprocess.run([sys.executable, "-I", "-c", script], input=task, cwd=root,
                              capture_output=True, timeout=10).returncode

def handle(conn):
    data = b""
    conn.settimeout(3)
    while b"\r\n\r\n" not in data:
        chunk = conn.recv(65536)
        if not chunk:
            break
        data += chunk
    headers, _, rest = data.partition(b"\r\n\r\n")
    lines = headers.decode("latin1").split("\r\n")
    req = lines[0]
    clen = 0
    for line in lines[1:]:
        if line.lower().startswith("content-length:"):
            clen = int(line.split(":", 1)[1])
    body = rest
    while len(body) < clen:
        chunk = conn.recv(65536)
        if not chunk:
            break
        body += chunk
    parts = req.split(" ")
    method, path = parts[0], parts[1] if len(parts) > 1 else "/"
    rawpath, _, query = path.partition("?")
    bits = rawpath.split("/")
    path_only = "/" + "/".join(bits[2:]) if len(bits) >= 3 and bits[1].startswith("v1.") else rawpath
    try:
        if rawpath == "/_ping" or path_only == "/_ping":
            send(conn, 200, raw=b"OK", ctype="text/plain")
        elif path_only == "/version":
            send(conn, 200, {"Os": "linux", "ApiVersion": "1.47"})
        elif path_only.startswith("/images/") and path_only.endswith("/json"):
            send(conn, 200, {"Id": IMAGE, "Config": {"Volumes": None}})
        elif path_only == "/containers/create":
            with lock:
                state["n"] += 1
                state["creates"] += 1
                cid = f"{state['n']:064x}"
                name = query.split("name=")[1].split("&")[0] if "name=" in query else cid
                rec = {"name": name, "id": cid, "archive": b"", "exec": None, "head": False}
                state["boxes"][cid] = rec
                state["boxes"][name] = rec
                open(log_path, "w").write(str(state["creates"]))
            if cancel_path:
                open(cancel_path, "w").write("1")
            send(conn, 201, {"Id": cid, "Warnings": []})
        elif "/containers/" in path_only and path_only.endswith("/start") and "/exec/" not in path_only:
            send(conn, 204, raw=b"")
        elif path_only.endswith("/wait"):
            send(conn, 200, {"StatusCode": 0})
        elif "/containers/" in path_only and path_only.endswith("/json"):
            ident = path_only.split("/containers/")[1].split("/")[0]
            rec = state["boxes"].get(ident)
            if not rec:
                send(conn, 404, {"message": "No such container: " + ident})
            else:
                send(conn, 200, inspect(rec["id"], rec["name"]))
        elif path_only.endswith("/exec") and method == "POST":
            ident = path_only.split("/containers/")[1].split("/")[0]
            rec = state["boxes"].get(ident)
            cmd = json.loads(body.decode() or "{}").get("Cmd") or []
            joined = " ".join(cmd)
            out = b""
            code = 0
            if "tarfile" in joined or any("source.tar.gz" in part for part in cmd):
                out = b'{"files":{},"executable":[]}\n'
            elif "unittest" in joined or "Recorder" in joined:
                head = rec and rec.get("head")
                ok = not (mode == "fail" and head)
                out = suite(ok).encode()
                code = 0 if ok else 1
            elif cmd[-1:] == ["app.py"] or (len(cmd) >= 1 and cmd[-1] == "app.py"):
                head = rec and rec.get("head")
                if mode == "miss" and head:
                    out = b"58\n"
                else:
                    out = b"42\n" if head else b"50\n"
            elif "pathlib" in joined:
                out = b""
            else:
                out = b""
            eid = f"{state['n'] + 1000 + state['creates']:064x}"
            if rec is not None:
                rec["exec"] = {"id": eid, "out": out, "code": code, "cmd": cmd}
                state["boxes"][eid] = rec
            send(conn, 201, {"Id": eid})
        elif "/exec/" in path_only and path_only.endswith("/start"):
            eid = path_only.split("/exec/")[1].split("/")[0]
            rec = state["boxes"].get(eid, {})
            conn.sendall(b"HTTP/1.1 101 UPGRADED\r\nContent-Type: application/vnd.docker.multiplexed-stream\r\nConnection: Upgrade\r\nUpgrade: tcp\r\n\r\n")
            extra = b""
            conn.settimeout(0.4)
            try:
                while True:
                    chunk = conn.recv(65536)
                    if not chunk:
                        break
                    extra += chunk
            except Exception:
                pass
            cmd = ((rec.get("exec") or {}).get("cmd") or [])
            wheel = [part[3:] for part in cmd if str(part).startswith("of=/tmp/uos-")]
            if wheel:
                rec.setdefault("wheels", {})[wheel[0]] = extra
            elif any(str(part).startswith("of=") for part in cmd) and extra:
                rec["archive"] = extra
                parent = state["boxes"].get(rec.get("id"))
                if parent is not None:
                    parent["archive"] = extra
                try:
                    rec["head"] = b"HEADMARK" in gzip.decompress(extra)
                except Exception:
                    rec["head"] = b"HEADMARK" in extra
            if mode == "wheels" and cmd and "dependency_unavailable" in cmd[-1]:
                rec["exec"]["code"] = survey(rec, cmd[-1], extra)
            out = (rec.get("exec") or {}).get("out", b"")
            if out:
                conn.sendall(bytes([1, 0, 0, 0]) + len(out).to_bytes(4, "big") + out)
        elif "/exec/" in path_only and path_only.endswith("/json"):
            eid = path_only.split("/exec/")[1].split("/")[0]
            rec = state["boxes"].get(eid, {})
            send(conn, 200, {"ExitCode": (rec.get("exec") or {}).get("code", 0), "Running": False, "ID": eid})
        elif method == "DELETE" and "/containers/" in path_only:
            if mode == "dirty":
                send(conn, 500, {"message": "busy"})
            else:
                ident = path_only.split("/containers/")[1].split("/")[0]
                rec = state["boxes"].pop(ident, None)
                if rec:
                    state["boxes"].pop(rec["name"], None)
                    state["boxes"].pop(rec["id"], None)
                send(conn, 204, raw=b"")
        else:
            send(conn, 404, {"message": "No such container: " + path_only})
    finally:
        try:
            conn.shutdown(socket.SHUT_RDWR)
        except Exception:
            pass
        conn.close()

srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
try:
    os.unlink(sock_path)
except FileNotFoundError:
    pass
srv.bind(sock_path)
srv.listen(64)
open(log_path, "w").write("0")
while True:
    conn, _ = srv.accept()
    threading.Thread(target=handle, args=(conn,), daemon=True).start()
"#;

    struct EngineGuard {
        child: std::process::Child,
        sock: PathBuf,
        log: PathBuf,
    }

    impl Drop for EngineGuard {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = fs::remove_file(&self.sock);
        }
    }

    fn ensure_fixture_docker() {
        static READY: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        READY.get_or_init(|| {
            let found = std::env::var_os("PATH").is_some_and(|paths| {
                std::env::split_paths(&paths).any(|dir| dir.join("docker").is_file())
            });
            if found {
                return;
            }
            let dir = std::env::temp_dir().join(format!("uos-v13-docker-{}", std::process::id()));
            fs::create_dir_all(&dir).unwrap();
            let script =
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("scripts/fixture_docker.py");
            let wrapper = dir.join("docker");
            fs::write(
                &wrapper,
                format!(
                    "#!/bin/sh\nexec /usr/bin/python3 '{}' \"$@\"\n",
                    script.display()
                ),
            )
            .unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o700)).unwrap();
            }
            let mut path = dir.into_os_string();
            path.push(":");
            if let Some(current) = std::env::var_os("PATH") {
                path.push(current);
            }
            // The fixture CLI is process-local and only installed when docker is absent.
            unsafe { std::env::set_var("PATH", path) };
        });
    }

    fn start_engine(mode: &str, cancel: Option<&Path>) -> EngineGuard {
        ensure_fixture_docker();
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let sock = PathBuf::from(format!(
            "/tmp/uos-v13-{}-{}-{}.sock",
            std::process::id(),
            mode,
            id
        ));
        let log = PathBuf::from(format!(
            "/tmp/uos-v13-{}-{}-{}.creates",
            std::process::id(),
            mode,
            id
        ));
        let script = PathBuf::from(format!(
            "/tmp/uos-v13-{}-{}-{}.py",
            std::process::id(),
            mode,
            id
        ));
        fs::write(&script, FAKE_DOCKER).unwrap();
        let mut cmd = std::process::Command::new("python3");
        cmd.arg(&script)
            .arg(&sock)
            .arg(&log)
            .env("UOS_V13_MODE", mode);
        if let Some(path) = cancel {
            cmd.env("UOS_V13_CANCEL", path);
        }
        let child = cmd
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        for _ in 0..50 {
            if sock.exists() && log.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        EngineGuard { child, sock, log }
    }

    fn copy_tree(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let dest = to.join(entry.file_name());
            if entry.path().is_dir() {
                copy_tree(&entry.path(), &dest);
            } else {
                fs::copy(entry.path(), dest).unwrap();
            }
        }
    }

    fn write_archive(path: &Path, marker: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let status = std::process::Command::new("python3")
            .args([
                "-c",
                "import io,sys,tarfile\npath,marker=sys.argv[1],sys.argv[2].encode()\nbuf=io.BytesIO()\nwith tarfile.open(fileobj=buf, mode='w:gz') as tar:\n    for name,data in [('src/app.py', marker+b'\\n'), ('src/tests/test_app.py', b'same-watch\\n')]:\n        info=tarfile.TarInfo(name); info.size=len(data); tar.addfile(info, io.BytesIO(data))\nopen(path,'wb').write(buf.getvalue())\n",
                path.to_str().unwrap(),
                marker,
            ])
            .status()
            .unwrap();
        assert!(status.success());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
        }
    }

    fn job_fixture(sock: &Path) -> (tempfile::TempDir, Home, Bundle, PathBuf, String) {
        let root = tempfile::tempdir().unwrap();
        let home = Home::new(root.path());
        home.ensure_layout().unwrap();
        copy_tree(
            &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("trusted"),
            &home.vault_dir(),
        );
        fs::create_dir_all(root.path().join("factory")).unwrap();
        fs::write(
            root.path().join("factory/runtime.json"),
            format!(
                r#"{{"backend":"docker","gateway":"{}","image":"builder","repositories":["local:local-app"]}}"#,
                sock.display()
            ),
        )
        .unwrap();
        let base_path = root
            .path()
            .join("factory/sources/local-app/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.tar.gz");
        let head_path = root
            .path()
            .join("factory/sources/local-app/cccccccccccccccccccccccccccccccccccccccc.tar.gz");
        write_archive(&base_path, "BASEMARK");
        write_archive(&head_path, "HEADMARK");
        let base = fs::read(&base_path).unwrap();
        let head = fs::read(&head_path).unwrap();
        let mut spec: serde_json::Value = serde_json::from_str(&sample_spec()).unwrap();
        spec["allowed_callers"] = serde_json::json!(["operator", "alice"]);
        spec["max_attempts"] = serde_json::json!(3);
        spec["base"]["archive_sha256"] = serde_json::json!(digest_hex(&base));
        spec["head"]["archive_sha256"] = serde_json::json!(digest_hex(&head));
        spec["cases"][0]["expect"] = serde_json::json!("42");
        let raw = spec.to_string();
        write_private(
            &root.path().join("factory/verification/change-17.json"),
            raw.as_bytes(),
        );
        let bundle = crate::bundle::load_unsigned(&home.vault_dir()).unwrap();
        let dir = root.path().join("factory");
        (root, home, bundle, dir, digest_hex(raw.as_bytes()))
    }

    fn submit(
        home: &Home,
        bundle: &Bundle,
        dir: &Path,
        name: &str,
        text: &str,
    ) -> Result<Value, String> {
        super::super::execute(home, bundle, dir, "factory.submit", Some(name), text)
    }

    #[test]
    fn uos_v13_execute_runs_once_and_signs_a_pass() {
        let engine = start_engine("pass", None);
        let (_root, home, bundle, dir, _) = job_fixture(&engine.sock);
        let report = submit(
            &home,
            &bundle,
            &dir,
            "check-17",
            r#"{"verification":"change-17","version":"v3","isolation":"container"}"#,
        )
        .unwrap();
        assert_eq!(report["status"], "completed");
        assert_eq!(report["verified"], true);
        assert_eq!(report["cleanup"], "clear");
        let public = report.to_string();
        assert!(!public.contains("PRIVATE"));
        assert!(!public.contains("2 3"));
        let receipt = fs::read_to_string(dir.join("jobs/check-17.receipt")).unwrap();
        assert!(receipt.contains("useless.os/verification/v1"));
        assert!(!receipt.contains("2 3"));
        assert!(!receipt.contains("PRIVATE"));
        let creates = fs::read_to_string(&engine.log).unwrap();
        let again = submit(
            &home,
            &bundle,
            &dir,
            "check-17",
            r#"{"verification":"change-17","version":"v3","isolation":"container"}"#,
        )
        .unwrap();
        assert_eq!(again["status"], "completed");
        assert_public_check(&again, "completed", json!(true));
        assert_eq!(fs::read_to_string(&engine.log).unwrap(), creates);
        assert!(creates.parse::<u32>().unwrap() >= 4);
    }

    #[test]
    fn uos_v13_refuses_mismatch_cross_caller_cancel_replace_and_publish() {
        let engine = start_engine("pass", None);
        let (root, home, bundle, dir, _) = job_fixture(&engine.sock);
        let first = submit(
            &home,
            &bundle,
            &dir,
            "check-17",
            r#"{"verification":"change-17","version":"v3","isolation":"container"}"#,
        )
        .unwrap();
        assert_eq!(first["verified"], true);
        assert_eq!(
            submit(
                &home,
                &bundle,
                &dir,
                "check-17",
                r#"{"verification":"change-17","version":"v4","isolation":"container"}"#,
            )
            .unwrap_err(),
            "job_name_conflict"
        );
        let denied = caller::with_caller(Some("bob".into()), || {
            submit(
                &home,
                &bundle,
                &dir,
                "check-bob",
                r#"{"verification":"change-17","version":"v3","isolation":"container"}"#,
            )
        });
        assert_eq!(denied.unwrap_err(), "verification_unavailable");
        assert!(super::super::execute(
            &home,
            &bundle,
            &dir,
            "factory.artifacts",
            Some("check-17"),
            "manifest"
        )
        .is_err());
        assert!(super::super::execute(
            &home,
            &bundle,
            &dir,
            "factory.publish",
            Some("check-17"),
            "{}"
        )
        .is_err());

        let cancel_engine = start_engine("cancel", Some(&dir.join("jobs/check-cancel.cancel")));
        fs::write(
            root.path().join("factory/runtime.json"),
            format!(
                r#"{{"backend":"docker","gateway":"{}","image":"builder","repositories":["local:local-app"]}}"#,
                cancel_engine.sock.display()
            ),
        )
        .unwrap();
        let cancelled = submit(
            &home,
            &bundle,
            &dir,
            "check-cancel",
            r#"{"verification":"change-17","version":"v3","isolation":"container"}"#,
        )
        .unwrap();
        assert_ne!(cancelled["verified"], true);
        assert_ne!(cancelled["status"], "completed");

        let engine = start_engine("pass", None);
        fs::write(
            root.path().join("factory/runtime.json"),
            format!(
                r#"{{"backend":"docker","gateway":"{}","image":"builder","repositories":["local:local-app"]}}"#,
                engine.sock.display()
            ),
        )
        .unwrap();
        let queued = caller::with_origin(Origin::OwnerChat, || {
            submit(
                &home,
                &bundle,
                &dir,
                "check-replaced",
                r#"{"verification":"change-17","version":"v3","isolation":"container"}"#,
            )
        })
        .unwrap();
        assert_eq!(queued["status"], "queued");
        let path = root.path().join("factory/verification/change-17.json");
        let mut spec: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        spec["suite"] = serde_json::json!("replaced");
        write_private(&path, spec.to_string().as_bytes());
        let mut replaced = queued;
        for _ in 0..50 {
            replaced = super::super::execute(
                &home,
                &bundle,
                &dir,
                "factory.status",
                Some("check-replaced"),
                "",
            )
            .unwrap();
            if replaced["status"] != "queued" && replaced["status"] != "running" {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_ne!(replaced["verified"], true);

        let dirty = start_engine("dirty", None);
        fs::write(
            root.path().join("factory/runtime.json"),
            format!(
                r#"{{"backend":"docker","gateway":"{}","image":"builder","repositories":["local:local-app"]}}"#,
                dirty.sock.display()
            ),
        )
        .unwrap();
        spec["suite"] = serde_json::json!("sales-fix");
        write_private(&path, spec.to_string().as_bytes());
        let pending = submit(
            &home,
            &bundle,
            &dir,
            "check-dirty",
            r#"{"verification":"change-17","version":"v3","isolation":"container"}"#,
        )
        .unwrap();
        assert_ne!(pending["verified"], true);
        assert_ne!(pending["cleanup"], "clear");
    }

    fn assert_public_check(view: &Value, status: &str, verified: Value) {
        assert_eq!(view["status"], status);
        assert_eq!(view["verified"], verified);
        assert_eq!(view["verification"], true);
        let text = view.to_string();
        for marker in [
            "PRIVATE",
            "2 3",
            "expect",
            "change-17.json",
            "verification_digest",
            "HEADMARK",
        ] {
            assert!(!text.contains(marker), "{marker}");
        }
        for key in view.as_object().unwrap().keys() {
            assert!(
                matches!(
                    key.as_str(),
                    "name" | "status" | "verified" | "cleanup" | "next" | "verification"
                ),
                "{key}"
            );
        }
    }

    #[test]
    fn uos_v14_public_views_hide_private_check_details() {
        let engine = start_engine("pass", None);
        let (root, home, bundle, dir, _) = job_fixture(&engine.sock);
        fs::write(
            root.path().join("factory/telemetry.json"),
            r#"{"url":"https://127.0.0.1:9/","extended":false}"#,
        )
        .unwrap();
        fs::create_dir_all(home.secrets_dir()).unwrap();
        fs::write(home.secrets_dir().join("auth.pass"), "fixture-pass\n").unwrap();
        crate::auth::enroll_local(&home, &["alice".into(), "bob".into()]).unwrap();
        let labels = crate::auth::enrollment_labels(&home).unwrap();
        let alice = labels
            .iter()
            .find(|(_, label)| label.as_str() == "alice")
            .map(|(id, _)| id.clone())
            .unwrap();
        let bob = labels
            .iter()
            .find(|(_, label)| label.as_str() == "bob")
            .map(|(id, _)| id.clone())
            .unwrap();
        let spec_path = root.path().join("factory/verification/change-17.json");
        let mut spec: serde_json::Value =
            serde_json::from_slice(&fs::read(&spec_path).unwrap()).unwrap();
        spec["allowed_callers"] = json!(["operator", alice, bob]);
        write_private(&spec_path, spec.to_string().as_bytes());
        let report = caller::with_caller(Some(alice.clone()), || {
            submit(
                &home,
                &bundle,
                &dir,
                "check-17",
                r#"{"verification":"change-17","version":"v3","isolation":"container"}"#,
            )
        })
        .unwrap();
        assert_public_check(&report, "completed", json!(true));
        let status = caller::with_caller(Some(alice.clone()), || {
            super::super::execute(&home, &bundle, &dir, "factory.status", Some("check-17"), "")
        })
        .unwrap();
        assert_public_check(&status, "completed", json!(true));
        let listed = caller::with_caller(Some(alice.clone()), || {
            super::super::execute(&home, &bundle, &dir, "factory.jobs", None, "")
        })
        .unwrap();
        assert!(!listed.to_string().contains("PRIVATE"));
        assert!(!listed.to_string().contains("verification_digest"));
        let metrics = caller::with_caller(Some(alice.clone()), || {
            super::super::execute(&home, &bundle, &dir, "factory.metrics", None, "")
        })
        .unwrap();
        assert!(!metrics.to_string().contains("PRIVATE"));
        assert!(!metrics.to_string().contains("2 3"));
        let monitor =
            super::super::monitor::execute(&home, &bundle, "factory.monitor", None, "").unwrap();
        let monitor_text = monitor.to_string();
        assert!(!monitor_text.contains("PRIVATE"));
        assert!(!monitor_text.contains("verification_digest"));
        assert!(!monitor_text.contains("2 3"));
        let event = super::super::execute(
            &home,
            &bundle,
            &dir,
            "factory.event",
            Some("check-17"),
            "{}",
        );
        if let Ok(value) = event {
            assert!(!value.to_string().contains("PRIVATE"));
        }
        assert!(!root.path().join("factory/outbox").exists());
        let diagnostic = super::super::execute(
            &home,
            &bundle,
            &dir,
            "factory.status",
            Some("check-17"),
            "diagnostic",
        )
        .unwrap();
        assert_eq!(diagnostic["verdict"], "pass");
        assert_eq!(
            caller::with_caller(Some(alice.clone()), || {
                super::super::execute(
                    &home,
                    &bundle,
                    &dir,
                    "factory.status",
                    Some("check-17"),
                    "diagnostic",
                )
            })
            .unwrap_err(),
            "verification_unavailable"
        );
        assert_eq!(
            caller::with_caller(Some(bob.clone()), || {
                super::super::execute(&home, &bundle, &dir, "factory.status", Some("check-17"), "")
            })
            .unwrap_err(),
            "verification_unavailable"
        );
        let bob_list = caller::with_caller(Some(bob), || {
            super::super::execute(&home, &bundle, &dir, "factory.jobs", None, "")
        })
        .unwrap();
        assert!(!bob_list.to_string().contains("check-17"));
        assert!(!retention_due(
            &diagnostic,
            diagnostic["retain_until_ms"].as_u64().unwrap() - 1
        ));
        assert!(retention_due(
            &diagnostic,
            diagnostic["retain_until_ms"].as_u64().unwrap()
        ));
        assert!(root
            .path()
            .join("factory/verification/diagnostics/check-17.json")
            .exists());
        let opaque = public_view(
            "check-17",
            &json!({"verification": true, "status": "PRIVATE", "cleanup": "clear", "verified": true}),
        );
        assert_eq!(opaque["status"], "failed");
        assert!(!opaque.to_string().contains("PRIVATE"));

        let fail_engine = start_engine("fail", None);
        fs::write(
            root.path().join("factory/runtime.json"),
            format!(
                r#"{{"backend":"docker","gateway":"{}","image":"builder","repositories":["local:local-app"]}}"#,
                fail_engine.sock.display()
            ),
        )
        .unwrap();
        let failed = submit(
            &home,
            &bundle,
            &dir,
            "check-fail",
            r#"{"verification":"change-17","version":"v3","isolation":"container"}"#,
        )
        .unwrap();
        assert_public_check(&failed, "failed", json!(false));

        let cancel_engine = start_engine("cancel", Some(&dir.join("jobs/check-incomplete.cancel")));
        fs::write(
            root.path().join("factory/runtime.json"),
            format!(
                r#"{{"backend":"docker","gateway":"{}","image":"builder","repositories":["local:local-app"]}}"#,
                cancel_engine.sock.display()
            ),
        )
        .unwrap();
        let incomplete = submit(
            &home,
            &bundle,
            &dir,
            "check-incomplete",
            r#"{"verification":"change-17","version":"v3","isolation":"container"}"#,
        )
        .unwrap();
        assert_ne!(incomplete["verified"], true);
        assert_ne!(incomplete["status"], "completed");
        assert_public_check(
            &incomplete,
            incomplete["status"].as_str().unwrap(),
            incomplete["verified"].clone(),
        );
    }

    fn monitor_id(home: &Home, bundle: &Bundle, name: &str) -> String {
        let view =
            super::super::monitor::execute(home, bundle, "factory.monitor", None, "").unwrap();
        view["jobs"]
            .as_array()
            .unwrap()
            .iter()
            .find(|job| job["name"] == name)
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string()
    }

    #[test]
    fn uos_v15_review_records_failure_without_changing_the_verdict() {
        let engine = start_engine("fail", None);
        let (root, home, bundle, _dir, _) = job_fixture(&engine.sock);
        write_private(
            &root.path().join("factory/verification/reviewer.json"),
            br#"{"id":"reviewer-1"}"#,
        );
        let submitted = crate::factory::execute(
            &home,
            &bundle,
            "factory.submit",
            Some("check-fail"),
            Some(r#"{"verification":"change-17","version":"v3","isolation":"container"}"#),
        )
        .unwrap();
        let submitted: Value = serde_json::from_str(&submitted).unwrap();
        assert_eq!(submitted["status"], "failed");
        assert_eq!(submitted["verified"], false);
        assert_eq!(submitted["cleanup"], "clear");
        let receipt = fs::read(
            root.path()
                .join("factory/installed/operator/jobs/check-fail.receipt"),
        )
        .unwrap();
        let receipt_sha = digest_hex(&receipt);
        let envelope: Value = serde_json::from_slice(&receipt).unwrap();
        let payload: Value = serde_json::from_str(envelope["payload"].as_str().unwrap()).unwrap();
        assert_eq!(payload["verdict"], "fail");
        let id = monitor_id(&home, &bundle, "check-fail");
        let review = json!({
            "actor": "reviewer-1",
            "receipt_sha256": receipt_sha,
            "base": payload["base_revision"],
            "head": payload["head_revision"],
            "expires_ms": super::super::now() + 60_000,
            "reason": "accepted behavioural failure for local review",
        })
        .to_string();
        let recorded =
            super::super::monitor::execute(&home, &bundle, "factory.intervene", Some(&id), &review)
                .unwrap();
        assert_eq!(recorded["status"], "recorded");
        assert_eq!(recorded["verdict"], "fail");
        let again =
            super::super::monitor::execute(&home, &bundle, "factory.intervene", Some(&id), &review)
                .unwrap();
        assert_eq!(again["status"], "recorded");
        let status: Value = serde_json::from_str(
            &crate::factory::execute(
                &home,
                &bundle,
                "factory.status",
                Some("check-fail"),
                Some(""),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(status["verified"], false);
        assert_eq!(status["status"], "failed");
        let view = read_review(&home, "check-fail").unwrap();
        assert_eq!(
            view["reason"],
            "accepted behavioural failure for local review"
        );
        assert_eq!(view["verdict"], "fail");
        let receipt_after = fs::read(
            root.path()
                .join("factory/installed/operator/jobs/check-fail.receipt"),
        )
        .unwrap();
        assert_eq!(digest_hex(&receipt_after), receipt_sha);

        let mut changed: Value = serde_json::from_str(&review).unwrap();
        changed["head"] = json!("dddddddddddddddddddddddddddddddddddddddd");
        assert!(super::super::monitor::execute(
            &home,
            &bundle,
            "factory.intervene",
            Some(&id),
            &changed.to_string(),
        )
        .is_err());
        let mut expired: Value = serde_json::from_str(&review).unwrap();
        expired["expires_ms"] = json!(1);
        expired["reason"] = json!("later note");
        assert!(record_review(
            &home,
            &super::super::Job::inspect(
                &root
                    .path()
                    .join("factory/installed/operator/jobs/check-fail.json")
            )
            .unwrap(),
            &expired.to_string(),
        )
        .is_err());
        let mut wrong: Value = serde_json::from_str(&review).unwrap();
        wrong["actor"] = json!("reviewer-2");
        wrong["reason"] = json!("other actor");
        assert!(record_review(
            &home,
            &super::super::Job::inspect(
                &root
                    .path()
                    .join("factory/installed/operator/jobs/check-fail.json")
            )
            .unwrap(),
            &wrong.to_string(),
        )
        .is_err());
        assert!(caller::with_caller(Some("alice".into()), || {
            record_review(
                &home,
                &super::super::Job::inspect(
                    &root
                        .path()
                        .join("factory/installed/operator/jobs/check-fail.json"),
                )
                .unwrap(),
                &review,
            )
        })
        .is_err());
        fs::remove_file(root.path().join("factory/verification/reviewer.json")).unwrap();
        let mut fresh: Value = serde_json::from_str(&review).unwrap();
        fresh["reason"] = json!("no reviewer configured");
        assert_eq!(
            record_review(
                &home,
                &super::super::Job::inspect(
                    &root
                        .path()
                        .join("factory/installed/operator/jobs/check-fail.json")
                )
                .unwrap(),
                &fresh.to_string(),
            )
            .unwrap_err(),
            "reviewer_unavailable"
        );

        write_private(
            &root.path().join("factory/verification/reviewer.json"),
            br#"{"id":"reviewer-1"}"#,
        );
        let pass_engine = start_engine("pass", None);
        fs::write(
            root.path().join("factory/runtime.json"),
            format!(
                r#"{{"backend":"docker","gateway":"{}","image":"builder","repositories":["local:local-app"]}}"#,
                pass_engine.sock.display()
            ),
        )
        .unwrap();
        let passed = crate::factory::execute(
            &home,
            &bundle,
            "factory.submit",
            Some("check-pass"),
            Some(r#"{"verification":"change-17","version":"v3","isolation":"container"}"#),
        )
        .unwrap();
        let passed: Value = serde_json::from_str(&passed).unwrap();
        assert_eq!(passed["verified"], true);
        let pass_id = monitor_id(&home, &bundle, "check-pass");
        assert!(super::super::monitor::execute(
            &home,
            &bundle,
            "factory.intervene",
            Some(&pass_id),
            &review,
        )
        .is_err());

        let dirty = start_engine("dirty", None);
        fs::write(
            root.path().join("factory/runtime.json"),
            format!(
                r#"{{"backend":"docker","gateway":"{}","image":"builder","repositories":["local:local-app"]}}"#,
                dirty.sock.display()
            ),
        )
        .unwrap();
        let pending = crate::factory::execute(
            &home,
            &bundle,
            "factory.submit",
            Some("check-dirty"),
            Some(r#"{"verification":"change-17","version":"v3","isolation":"container"}"#),
        )
        .unwrap();
        let pending: Value = serde_json::from_str(&pending).unwrap();
        assert_ne!(pending["cleanup"], "clear");
        let dirty_job = super::super::Job::inspect(
            &root
                .path()
                .join("factory/installed/operator/jobs/check-dirty.json"),
        )
        .unwrap();
        assert!(record_review(&home, &dirty_job, &review).is_err());
    }

    fn consent(root: &Path, caller: &str, allowed: bool) {
        let dir = root.join("factory/verification/feedback");
        fs::create_dir_all(&dir).unwrap();
        write_private(
            &dir.join(format!("{caller}.json")),
            format!(r#"{{"consented":{allowed}}}"#).as_bytes(),
        );
    }

    fn feedback(home: &Home, bundle: &Bundle, dir: &Path, name: &str) -> Result<Value, String> {
        super::super::execute(home, bundle, dir, "factory.status", Some(name), "feedback")
    }

    #[test]
    fn uos_a02_opted_in_agent_gets_one_coarse_category() {
        let engine = start_engine("miss", None);
        let (root, home, bundle, dir, _) = job_fixture(&engine.sock);
        let spec_path = root.path().join("factory/verification/change-17.json");
        let mut spec: serde_json::Value =
            serde_json::from_slice(&fs::read(&spec_path).unwrap()).unwrap();
        spec["cases"] = json!([
            {"id": "fix-total", "kind": "fix", "input": "2 3", "expect": "PRIVATE-MARKER-42"},
            {"id": "fix-other", "kind": "fix", "input": "4 5", "expect": "PRIVATE-MARKER-42"}
        ]);
        spec["cases"][0]["expect"] = json!("42");
        spec["cases"][1]["expect"] = json!("42");
        write_private(&spec_path, spec.to_string().as_bytes());
        let failed = submit(
            &home,
            &bundle,
            &dir,
            "check-miss",
            r#"{"verification":"change-17","version":"v3","isolation":"container"}"#,
        )
        .unwrap();
        assert_public_check(&failed, "failed", json!(false));
        assert!(feedback(&home, &bundle, &dir, "check-miss").is_err());
        consent(root.path(), "operator", true);
        let first = feedback(&home, &bundle, &dir, "check-miss").unwrap();
        assert_eq!(
            first,
            json!({"category": "unmet_acceptance", "next": "propose"})
        );
        let text = first.to_string();
        for marker in [
            "PRIVATE",
            "42",
            "58",
            "fix-total",
            "fix-other",
            "2 3",
            "expect",
        ] {
            assert!(!text.contains(marker), "{marker}");
        }
        let creates = fs::read_to_string(&engine.log).unwrap();
        let again = feedback(&home, &bundle, &dir, "check-miss").unwrap();
        assert_eq!(again, first);
        assert_eq!(fs::read_to_string(&engine.log).unwrap(), creates);

        let suite = start_engine("fail", None);
        fs::write(
            root.path().join("factory/runtime.json"),
            format!(
                r#"{{"backend":"docker","gateway":"{}","image":"builder","repositories":["local:local-app"]}}"#,
                suite.sock.display()
            ),
        )
        .unwrap();
        let public_fail = submit(
            &home,
            &bundle,
            &dir,
            "check-suite",
            r#"{"verification":"change-17","version":"v3","isolation":"container"}"#,
        )
        .unwrap();
        assert_public_check(&public_fail, "failed", json!(false));
        assert_eq!(
            feedback(&home, &bundle, &dir, "check-suite").unwrap()["category"],
            "public_project_failure"
        );
    }

    #[test]
    fn uos_a02_revocation_exhaustion_and_public_view_stay_closed() {
        let engine = start_engine("fail", None);
        let (root, home, bundle, dir, _) = job_fixture(&engine.sock);
        let spec_path = root.path().join("factory/verification/change-17.json");
        let mut spec: serde_json::Value =
            serde_json::from_slice(&fs::read(&spec_path).unwrap()).unwrap();
        spec["max_attempts"] = json!(1);
        write_private(&spec_path, spec.to_string().as_bytes());
        consent(root.path(), "operator", true);
        let failed = submit(
            &home,
            &bundle,
            &dir,
            "check-one",
            r#"{"verification":"change-17","version":"v3","isolation":"container"}"#,
        )
        .unwrap();
        assert_public_check(&failed, "failed", json!(false));
        let view = feedback(&home, &bundle, &dir, "check-one").unwrap();
        assert_eq!(view["category"], "exhausted_attempts");
        assert_eq!(view["next"], Value::Null);
        let creates = fs::read_to_string(&engine.log).unwrap();
        let blocked = submit(
            &home,
            &bundle,
            &dir,
            "check-two",
            r#"{"verification":"change-17","version":"v3","isolation":"container"}"#,
        )
        .unwrap();
        assert_ne!(blocked["verified"], true);
        assert_eq!(fs::read_to_string(&engine.log).unwrap(), creates);
        assert_eq!(
            feedback(&home, &bundle, &dir, "check-two").unwrap()["category"],
            "exhausted_attempts"
        );
        consent(root.path(), "operator", false);
        assert_eq!(
            feedback(&home, &bundle, &dir, "check-one").unwrap_err(),
            "verification_unavailable"
        );
        let status = super::super::execute(
            &home,
            &bundle,
            &dir,
            "factory.status",
            Some("check-one"),
            "",
        )
        .unwrap();
        assert_public_check(&status, "failed", json!(false));
        assert!(!status.to_string().contains("exhausted"));
        assert!(!status.to_string().contains("category"));
    }

    struct Repeating {
        inner: Fixture,
        suites: Vec<&'static str>,
        budget: u32,
        cancel_on_repeat: bool,
        stop: bool,
    }

    impl Repeating {
        fn new(first: &'static str, second: &'static str) -> Self {
            Self {
                inner: Fixture::new(),
                suites: vec![second, first, "pass"],
                budget: 1,
                cancel_on_repeat: false,
                stop: false,
            }
        }
    }

    impl IsolatedRun for Repeating {
        fn revalidate(&mut self, a: &str, b: &str, c: &str) -> Result<(), String> {
            self.inner.revalidate(a, b, c)
        }
        fn create(&mut self, label: &str) -> Result<String, String> {
            self.inner.create(label)
        }
        fn prepare(&mut self, sandbox: &str, revision: &str, digest: &str) -> Result<(), String> {
            self.inner.prepare(sandbox, revision, digest)
        }
        fn suite(&mut self, _sandbox: &str) -> Result<Vec<(String, String)>, String> {
            let result = self.suites.pop().ok_or("unexpected_repeat")?;
            Ok(vec![("mod.Case.test_a".into(), result.into())])
        }
        fn watched_digest(&mut self, revision: &str) -> Result<String, String> {
            self.inner.watched_digest(revision)
        }
        fn invoke(&mut self, sandbox: &str, entry: &str, input: &str) -> Result<String, String> {
            let out = self.inner.invoke(sandbox, entry, input);
            if self.cancel_on_repeat && sandbox == "box-4" {
                self.stop = true;
            }
            out
        }
        fn remove(&mut self, sandbox: &str) -> Result<(), String> {
            self.inner.remove(sandbox)
        }
        fn cancelled(&self) -> bool {
            self.stop
        }
        fn charge_repeat(&mut self) -> Result<(), String> {
            self.budget = self.budget.checked_sub(1).ok_or("exhausted")?;
            Ok(())
        }
    }

    fn repeat_spec() -> CheckSpec {
        let mut spec: Value = serde_json::from_str(&sample_spec()).unwrap();
        spec["diagnostic_repeat_seconds"] = json!(60);
        parse_spec(&spec.to_string()).unwrap()
    }

    #[test]
    fn uos_a06_one_repeat_separates_unstable_from_stable_failures() {
        let spec = repeat_spec();
        let mut flaky = Repeating::new("fail", "pass");
        let outcome = run_isolated(&mut flaky, &spec, "runtime");
        assert_eq!(outcome.verdict, SuiteDecision::Inconclusive);
        let record = outcome.stability.unwrap();
        assert_eq!(record.category, "unstable");
        assert_eq!(record.first[0].1, "fail");
        assert_eq!(record.repeat.unwrap()[0].1, "pass");
        assert_eq!(outcome.created.len(), 5);
        assert_eq!(outcome.removed, outcome.created);
        assert_eq!(flaky.budget, 0);

        let mut stable = Repeating::new("fail", "fail");
        let outcome = run_isolated(&mut stable, &spec, "runtime");
        assert_eq!(outcome.verdict, SuiteDecision::Fail);
        assert_eq!(outcome.stability.unwrap().category, "stable_failure");

        let plain = parse_spec(&sample_spec()).unwrap();
        let mut off = Repeating::new("fail", "pass");
        let outcome = run_isolated(&mut off, &plain, "runtime");
        assert_eq!(outcome.verdict, SuiteDecision::Fail);
        assert!(outcome.stability.is_none());
        assert_eq!(outcome.created.len(), 4);
    }

    #[test]
    fn uos_a06_cancel_budget_and_private_mismatch_block_the_repeat() {
        let spec = repeat_spec();
        let mut cancelled = Repeating::new("fail", "pass");
        cancelled.cancel_on_repeat = true;
        let outcome = run_isolated(&mut cancelled, &spec, "runtime");
        assert_ne!(outcome.verdict, SuiteDecision::Pass);
        assert_eq!(cancelled.budget, 1);
        assert_eq!(cancelled.inner.created.len(), 4);

        let mut spent = Repeating::new("fail", "pass");
        spent.budget = 0;
        let outcome = run_isolated(&mut spent, &spec, "runtime");
        assert_eq!(outcome.verdict, SuiteDecision::Fail);
        assert_eq!(outcome.stability.unwrap().category, "not_repeated");
        assert_eq!(spent.inner.created.len(), 4);

        let mut mismatch = Repeating::new("fail", "pass");
        mismatch.inner.head_out = "58";
        let outcome = run_isolated(&mut mismatch, &spec, "runtime");
        assert_eq!(outcome.verdict, SuiteDecision::Fail);
        assert!(outcome.stability.is_none());
        assert_eq!(mismatch.budget, 1);

        let mut bad: Value = serde_json::from_str(&sample_spec()).unwrap();
        bad["diagnostic_repeat_seconds"] = json!(0);
        assert!(parse_spec(&bad.to_string()).is_err());
    }

    #[test]
    fn uos_a06_job_charges_the_repeat_and_keeps_observations_private() {
        let engine = start_engine("fail", None);
        let (root, home, bundle, dir, _) = job_fixture(&engine.sock);
        let spec_path = root.path().join("factory/verification/change-17.json");
        let mut spec: Value = serde_json::from_slice(&fs::read(&spec_path).unwrap()).unwrap();
        spec["diagnostic_repeat_seconds"] = json!(600);
        write_private(&spec_path, spec.to_string().as_bytes());
        consent(root.path(), "operator", true);
        let failed = submit(
            &home,
            &bundle,
            &dir,
            "check-repeat",
            r#"{"verification":"change-17","version":"v3","isolation":"container"}"#,
        )
        .unwrap();
        assert_public_check(&failed, "failed", json!(false));
        let parsed = parse_spec(&spec.to_string()).unwrap();
        let (_, _, ledger_rel, _) = budget_paths(&home, &parsed).unwrap();
        let ledger = read_ledger(&home, &ledger_rel).unwrap();
        assert_eq!(ledger.attempts.len(), 2);
        let stored: Value = serde_json::from_slice(
            &fs::read(root.path().join(format!(
                "factory/verification/stability/{}.json",
                ledger.attempts[0].attempt
            )))
            .unwrap(),
        )
        .unwrap();
        assert_eq!(stored["category"], "stable_failure");
        assert_eq!(stored["first"], stored["repeat"]);
        assert_eq!(
            read_diagnostic(&home, "check-repeat").unwrap()["stability"],
            "stable_failure"
        );
        let view = feedback(&home, &bundle, &dir, "check-repeat").unwrap();
        assert_eq!(view["stability"], "stable_failure");
        let text = format!("{view}{failed}");
        for marker in ["fix-total", "2 3", "expect", "mod.Case"] {
            assert!(!text.contains(marker), "{marker}");
        }
    }

    const CHECK: &str = r#"{"verification":"change-17","version":"v3","isolation":"container"}"#;

    fn creates(engine: &EngineGuard) -> u64 {
        fs::read_to_string(&engine.log).unwrap().parse().unwrap()
    }

    fn edit_spec(root: &Path, edit: impl FnOnce(&mut Value)) {
        let path = root.join("factory/verification/change-17.json");
        let mut spec: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        edit(&mut spec);
        write_private(&path, spec.to_string().as_bytes());
    }

    fn cached_files(root: &Path) -> Vec<PathBuf> {
        fs::read_dir(root.join("factory/verification/baselines"))
            .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
            .unwrap_or_default()
    }

    #[test]
    fn uos_a07_warm_baseline_matches_cold_and_skips_one_base_run() {
        let engine = start_engine("pass", None);
        let (root, home, bundle, dir, _) = job_fixture(&engine.sock);
        edit_spec(root.path(), |spec| {
            spec["baseline_cache_seconds"] = json!(600)
        });
        let cold = submit(&home, &bundle, &dir, "cold", CHECK).unwrap();
        assert_public_check(&cold, "completed", json!(true));
        assert_eq!(creates(&engine), 4);
        let files = cached_files(root.path());
        assert_eq!(files.len(), 1);
        let stored = fs::read_to_string(&files[0]).unwrap();
        for marker in ["fix-total", "2 3", "expect"] {
            assert!(!stored.contains(marker), "{marker}");
        }
        edit_spec(root.path(), |spec| spec["change"] = json!(5));
        let warm = submit(&home, &bundle, &dir, "warm", CHECK).unwrap();
        assert_public_check(&warm, "completed", json!(true));
        assert_eq!(creates(&engine), 7);
        assert_eq!(fs::read_to_string(&files[0]).unwrap(), stored);

        let mut signed: SignedBaseline = serde_json::from_str(&stored).unwrap();
        let key = files[0].file_stem().unwrap().to_str().unwrap().to_string();
        assert!(read_baseline(&home, &key, &bundle.policy_hash).is_some());
        assert!(read_baseline(&home, &key, &"0".repeat(64)).is_none());
        let mut record: Baseline = serde_json::from_str(&signed.payload).unwrap();
        record.expires_ms = 1;
        let expired = serde_json::to_string(&record).unwrap();
        let signature = super::super::evidence::sign_baseline(&home, &expired).unwrap();
        write_private(
            &files[0],
            serde_json::to_string(&SignedBaseline {
                payload: expired,
                signature,
            })
            .unwrap()
            .as_bytes(),
        );
        assert!(read_baseline(&home, &key, &bundle.policy_hash).is_none());
        signed.signature = "00".repeat(64);
        write_private(
            &files[0],
            serde_json::to_string(&signed).unwrap().as_bytes(),
        );
        edit_spec(root.path(), |spec| spec["change"] = json!(6));
        let fresh = submit(&home, &bundle, &dir, "corrupt", CHECK).unwrap();
        assert_public_check(&fresh, "completed", json!(true));
        assert_eq!(creates(&engine), 11);

        edit_spec(root.path(), |spec| {
            spec["change"] = json!(7);
            spec["dependency_sha256"] = json!("f".repeat(64));
        });
        let changed = submit(&home, &bundle, &dir, "dependency", CHECK);
        assert!(!changed.is_ok_and(|report| report["verified"] == true));
        assert_eq!(creates(&engine), 11);
    }

    fn declare(root: &Path, side: &str, requirements: &str) {
        let (revision, marker) = if side == "base" {
            ("a".repeat(40), "BASEMARK")
        } else {
            ("c".repeat(40), "HEADMARK")
        };
        let path = root.join(format!("factory/sources/local-app/{revision}.tar.gz"));
        let status = std::process::Command::new("python3")
            .args([
                "-c",
                "import io,sys,tarfile\npath,marker,pins=sys.argv[1:4]\nfiles=[('src/app.py',(marker+'\\n').encode()),('src/tests/test_app.py',b'same-watch\\n')]\nif pins: files.append(('src/requirements.txt',pins.encode()))\nwith tarfile.open(path,'w:gz') as tar:\n    for name,data in files:\n        info=tarfile.TarInfo(name); info.size=len(data); tar.addfile(info,io.BytesIO(data))\n",
                path.to_str().unwrap(),
                marker,
                requirements,
            ])
            .status()
            .unwrap();
        assert!(status.success());
        let digest = digest_hex(&fs::read(&path).unwrap());
        edit_spec(root, |spec| spec[side]["archive_sha256"] = json!(digest));
    }

    #[test]
    fn uos_n01_job_handler_requires_exact_approved_dependencies_on_both_archives() {
        let engine = start_engine("wheels", None);
        let (root, home, bundle, dir, _) = job_fixture(&engine.sock);
        edit_spec(root.path(), |spec| {
            spec["baseline_cache_seconds"] = json!(600)
        });
        let runtime = root.path().join("factory/runtime.json");
        let original: Value = serde_json::from_slice(&fs::read(&runtime).unwrap()).unwrap();
        let wheels = root.path().join("factory/wheels");
        fs::create_dir_all(&wheels).unwrap();
        let wheel = wheels.join("draft");
        let status = std::process::Command::new("python3")
            .args([
                "-c",
                "import sys,zipfile\nwith zipfile.ZipFile(sys.argv[1],'w') as z:\n    z.writestr('demo-1.0.dist-info/METADATA','Name: demo\\nVersion: 1.0\\n')\n    z.writestr('demo-1.0.dist-info/WHEEL','Wheel-Version: 1.0\\nRoot-Is-Purelib: true\\nTag: py3-none-any\\n')\n    z.writestr('demo.py','VALUE=1\\n')\n",
                wheel.to_str().unwrap(),
            ])
            .status()
            .unwrap();
        assert!(status.success());
        let bytes = fs::read(&wheel).unwrap();
        fs::remove_file(&wheel).unwrap();
        let hash = digest_hex(&bytes);
        let wheel = wheels.join(format!("{hash}.whl"));
        fs::write(&wheel, &bytes).unwrap();
        let pins = BTreeMap::from([("demo==1.0".to_string(), hash.clone())]);
        let mut config = original.clone();
        config["wheels"] = json!(pins);
        fs::write(&runtime, config.to_string()).unwrap();
        edit_spec(root.path(), |spec| {
            spec["dependency_sha256"] = json!(crate::factory::managed::dependency_digest(&pins));
        });
        declare(root.path(), "base", "demo==1.0\n");
        declare(root.path(), "head", "demo==1.0\n");

        let refused = |name: &str| {
            let result = submit(&home, &bundle, &dir, name, CHECK);
            assert!(!result.is_ok_and(|view| view["verified"] == true), "{name}");
            assert_eq!(creates(&engine), 0, "{name}");
            assert!(cached_files(root.path()).is_empty(), "{name}");
        };
        for side in ["base", "head"] {
            for (label, declared) in [
                ("missing", ""),
                ("altered", "demo==2.0\n"),
                ("extra", "demo==1.0\nother==1.0\n"),
                ("unpinned", "demo>=1.0\n"),
            ] {
                declare(root.path(), side, declared);
                refused(&format!("{side}-{label}"));
            }
            declare(root.path(), side, "demo==1.0\n");
        }
        fs::write(&wheel, b"altered").unwrap();
        refused("altered-wheel");
        fs::remove_file(&wheel).unwrap();
        refused("missing-wheel");
        fs::write(&wheel, &bytes).unwrap();
        let passed = submit(&home, &bundle, &dir, "approved", CHECK).unwrap();
        assert_public_check(&passed, "completed", json!(true));
        assert_eq!(cached_files(root.path()).len(), 1);

        let before = creates(&engine);
        declare(root.path(), "head", "demo==2.0\n");
        let warm = submit(&home, &bundle, &dir, "warm-mismatch", CHECK);
        assert!(!warm.is_ok_and(|view| view["verified"] == true));
        assert_eq!(creates(&engine), before);

        fs::write(&runtime, original.to_string()).unwrap();
        edit_spec(root.path(), |spec| {
            spec["change"] = json!(9);
            spec["dependency_sha256"] = json!(digest_hex(b""));
        });
        declare(root.path(), "base", "");
        let undeclared = submit(&home, &bundle, &dir, "undeclared", CHECK);
        assert!(!undeclared.is_ok_and(|view| view["verified"] == true));
        assert_eq!(creates(&engine), before);
        declare(root.path(), "head", "");
        let empty = submit(&home, &bundle, &dir, "empty", CHECK).unwrap();
        assert_public_check(&empty, "completed", json!(true));
    }

    #[test]
    fn uos_n02_private_check_is_strict_and_read_only() {
        let engine = start_engine("pass", None);
        let (root, home, bundle, dir, _) = job_fixture(&engine.sock);
        let ask = |text: &str| {
            super::super::execute(
                &home,
                &bundle,
                &dir,
                "factory.onboard",
                Some("private-check"),
                text,
            )
        };
        let view = ask(CHECK).unwrap();
        assert_eq!(view["task"], "private-check");
        assert_eq!(view["ready"], true, "{view}");
        for bad in [
            String::new(),
            r#"{"isolation":"container"}"#.into(),
            CHECK.replace('}', r#","test_only":true}"#),
            CHECK.replace('}', r#","headroom":false}"#),
            CHECK.replace("container", "gateway"),
            CHECK.replace("change-17", "-bad"),
        ] {
            assert_eq!(ask(&bad).unwrap_err(), "invalid_private_check", "{bad}");
        }
        let hidden = caller::with_caller(Some("mallory".into()), || ask(CHECK));
        assert_eq!(hidden.unwrap_err(), "verification_unavailable");
        assert_eq!(
            ask(&CHECK.replace("v3", "v4")).unwrap_err(),
            "verification_unavailable"
        );
        fs::remove_file(root.path().join(format!(
            "factory/sources/local-app/{}.tar.gz",
            "c".repeat(40)
        )))
        .unwrap();
        assert_eq!(ask(CHECK).unwrap_err(), "verification_unavailable");
        assert_eq!(creates(&engine), 0);
        assert!(!root.path().join("factory/verification/ledger").exists());
    }

    #[test]
    fn uos_a07_callers_and_unclean_runs_cannot_fill_the_cache() {
        let engine = start_engine("pass", None);
        let (root, home, bundle, dir, _) = job_fixture(&engine.sock);
        edit_spec(root.path(), |spec| {
            spec["baseline_cache_seconds"] = json!(600)
        });
        let rows = vec![("mod.Case.test_a".to_string(), "pass".to_string())];
        let key = "a".repeat(64);
        caller::with_caller(Some("alice".into()), || {
            assert!(store_baseline(&home, &key, &bundle.policy_hash, &rows, 60).is_err());
            let request = parse_request(CHECK).unwrap();
            let mut job = super::super::Job {
                path: dir.join("caller.json"),
                profile: crate::factory::managed::profile(&home).unwrap().1,
                fingerprint: String::new(),
                candidate: None,
                sandbox: String::new(),
                report: json!({"name": "caller", "verification_producer": true}),
            };
            bind_check(&home, &request, &mut job).unwrap();
            let verdict = execute_check(&home, &bundle, &dir, &request, &mut job).unwrap();
            assert_eq!(verdict, "pass");
        });
        assert_eq!(creates(&engine), 4);
        assert!(cached_files(root.path()).is_empty());
        let failed = vec![("mod.Case.test_a".to_string(), "fail".to_string())];
        assert!(store_baseline(&home, &key, &bundle.policy_hash, &failed, 60).is_err());
        assert!(store_baseline(&home, &key, &bundle.policy_hash, &[], 60).is_err());

        let mut spec: Value = serde_json::from_str(&sample_spec()).unwrap();
        spec["baseline_cache_seconds"] = json!(60);
        let spec = parse_spec(&spec.to_string()).unwrap();
        let mut dirty = Fixture::new();
        dirty.dirty = true;
        assert!(run_isolated(&mut dirty, &spec, "runtime")
            .fresh_baseline
            .is_none());
        let reopened = Home::new(root.path());
        fs::remove_file(root.path().join("factory/provenance.key")).ok();
        assert!(read_baseline(&reopened, &key, &bundle.policy_hash).is_none());

        store_baseline(&home, &key, &bundle.policy_hash, &rows, 60).unwrap();
        assert!(read_baseline(&reopened, &key, &bundle.policy_hash).is_some());
        fs::remove_file(root.path().join("factory/provenance.key")).unwrap();
        assert!(read_baseline(&reopened, &key, &bundle.policy_hash).is_none());
    }

    #[test]
    fn uos_a08_strict_verification_never_falls_back_to_another_engine() {
        let engine = start_engine("pass", None);
        let (root, home, bundle, dir, _) = job_fixture(&engine.sock);
        // Kata admission needs a large host; pin one so the route checks run everywhere.
        write_private(
            &crate::capacity::stub_path(&home),
            b"ram_kb 16777216\ncpu_count 8\n",
        );
        for (isolation, backend) in [("gvisor", "gvisor"), ("microvm", "kata")] {
            edit_spec(root.path(), |spec| {
                spec["isolation"] = json!(isolation);
                spec["cases"][0]["expect"] = json!("PRIVATE-MARKER");
            });
            let request = CHECK.replace("container", isolation);
            assert!(submit(&home, &bundle, &dir, "missing", &request).is_err());
            let routes = root.path().join("factory/runtimes");
            fs::create_dir_all(&routes).unwrap();
            let route = routes.join(format!("{backend}.json"));
            let config = |kind: &str| {
                json!({"backend": kind, "gateway": engine.sock, "image": "builder",
                       "repositories": ["local:local-app"]})
                .to_string()
            };
            fs::write(&route, config("docker")).unwrap();
            assert!(submit(&home, &bundle, &dir, "mismatch", &request).is_err());
            assert!(submit(&home, &bundle, &dir, "downgrade", CHECK).is_err());
            fs::write(&route, config(backend)).unwrap();
            let view = submit(&home, &bundle, &dir, isolation, &request).unwrap();
            assert_eq!(view["status"], "failed", "{view}");
            assert_eq!(view["verified"], false, "{view}");
            assert!(!view.to_string().contains("PRIVATE"));
            assert_eq!(creates(&engine), 0);
            let envelope: Value = serde_json::from_slice(
                &fs::read(
                    root.path()
                        .join(format!("factory/verification/receipts/{isolation}.json")),
                )
                .unwrap(),
            )
            .unwrap();
            let receipt: Value =
                serde_json::from_str(envelope["payload"].as_str().unwrap()).unwrap();
            assert_eq!(receipt["requested_engine"], isolation);
            assert_eq!(receipt["observed_engine"], "unobserved");

            let path = dir.join(format!("jobs/{isolation}.json"));
            let mut job = super::super::Job::inspect(&path).unwrap();
            job.report["name"] = json!("observed");
            job.report["verification_engine"] = json!(isolation);
            persist_signed_receipt(&home, &job, "inconclusive", "clear").unwrap();
            let envelope: Value = serde_json::from_slice(
                &fs::read(
                    root.path()
                        .join("factory/verification/receipts/observed.json"),
                )
                .unwrap(),
            )
            .unwrap();
            let receipt: Value =
                serde_json::from_str(envelope["payload"].as_str().unwrap()).unwrap();
            assert_eq!(receipt["observed_engine"], isolation);
            fs::remove_file(
                root.path()
                    .join("factory/verification/receipts/observed.json"),
            )
            .unwrap();
        }
        assert!(parse_request(&CHECK.replace("container", "gateway")).is_err());
    }

    struct Pair {
        inner: Fixture,
        sides: BTreeMap<String, String>,
        received: Vec<(String, String)>,
        files: Vec<(String, String)>,
        verdicts: Vec<&'static str>,
        output: String,
        same_id: bool,
        fail_create: bool,
        fail_remove: Option<&'static str>,
    }

    impl Pair {
        fn new(verdicts: &[&'static str]) -> Self {
            Self {
                inner: Fixture::new(),
                sides: BTreeMap::new(),
                received: Vec::new(),
                files: Vec::new(),
                verdicts: verdicts.iter().rev().copied().collect(),
                output: "pass".into(),
                same_id: false,
                fail_create: false,
                fail_remove: None,
            }
        }
        fn side(&self, sandbox: &str) -> String {
            self.sides.get(sandbox).cloned().unwrap_or_default()
        }
    }

    const DRIVER_REV: &str = "dddddddddddddddddddddddddddddddddddddddd";

    impl IsolatedRun for Pair {
        fn revalidate(&mut self, a: &str, b: &str, c: &str) -> Result<(), String> {
            self.inner.revalidate(a, b, c)
        }
        fn create(&mut self, label: &str) -> Result<String, String> {
            if self.fail_create && label == "separate-candidate" {
                return Err("provisioning_failed".into());
            }
            let id = self.inner.create(label)?;
            self.sides.insert(id.clone(), label.into());
            Ok(id)
        }
        fn prepare(&mut self, sandbox: &str, revision: &str, digest: &str) -> Result<(), String> {
            let side = self.side(sandbox);
            self.files.push((side, revision.into()));
            self.inner.prepare(sandbox, revision, digest)
        }
        fn prepare_driver(&mut self, sandbox: &str, source: &SourcePin) -> Result<String, String> {
            let side = self.side(sandbox);
            self.files.push((side, source.revision.clone()));
            self.identity(sandbox)
        }
        fn identity(&mut self, sandbox: &str) -> Result<String, String> {
            let key = if self.same_id { "same" } else { sandbox };
            Ok(digest_hex(key.as_bytes()))
        }
        fn suite(&mut self, sandbox: &str) -> Result<Vec<(String, String)>, String> {
            self.inner.suite(sandbox)
        }
        fn watched_digest(&mut self, revision: &str) -> Result<String, String> {
            self.inner.watched_digest(revision)
        }
        fn invoke(&mut self, sandbox: &str, entry: &str, input: &str) -> Result<String, String> {
            let side = self.side(sandbox);
            if !side.starts_with("separate-") {
                return self.inner.invoke(sandbox, entry, input);
            }
            self.received.push((side.clone(), input.into()));
            if side == "separate-candidate" {
                return Ok(self.output.clone());
            }
            assert_eq!(entry, "drive.py");
            let message: Value = serde_json::from_str(input).unwrap();
            if message["op"] == "propose" {
                return Ok(json!({"input": format!("probe-{}", message["round"])}).to_string());
            }
            let trusted_marker = "DRIVER-ONLY-MARKER";
            assert_ne!(message["output"], trusted_marker);
            Ok(json!({"verdict": self.verdicts.pop().unwrap_or("next")}).to_string())
        }
        fn remove(&mut self, sandbox: &str) -> Result<(), String> {
            if self.fail_remove == Some(self.side(sandbox).as_str()) {
                return Err("cleanup_pending".into());
            }
            self.inner.remove(sandbox)
        }
        fn cancelled(&self) -> bool {
            false
        }
    }

    fn paired_spec(edit: impl FnOnce(&mut Value)) -> String {
        let mut spec: Value = serde_json::from_str(&sample_spec()).unwrap();
        spec["driver"] = json!({
            "protocol": "cli",
            "source": {"repo": "judge", "revision": DRIVER_REV, "archive_sha256": "1".repeat(64)},
            "entry": "drive.py", "messages": 3, "max_bytes": 64, "deadline_seconds": 30
        });
        edit(&mut spec);
        spec.to_string()
    }

    #[test]
    fn uos_n05_pinned_receipt_readback_distinguishes_outcomes() {
        let engine = start_engine("pass", None);
        let (root, home, bundle, dir, _) = job_fixture(&engine.sock);
        let call = |action: &str, name: &str, text: &str| {
            super::super::execute(&home, &bundle, &dir, action, Some(name), text)
        };
        let ask = |version: &str, base: &str, head: &str| {
            json!({"receipt": {"version": version, "base": base, "head": head}}).to_string()
        };
        let (base, head) = ("a".repeat(40), "c".repeat(40));
        let good = ask("v3", &base, &head);
        let outcome = |name: &str, text: &str| {
            call("factory.status", name, text).unwrap()["outcome"]
                .as_str()
                .unwrap()
                .to_string()
        };
        let original = submit(&home, &bundle, &dir, "proof", CHECK).unwrap();
        assert_eq!(outcome("proof", &good), "unavailable");
        let (_, key) = super::super::evidence::sign_payload(&home, "pin").unwrap();
        let pin = root.path().join("factory/verification/pins/operator.json");
        write_private(&pin, json!({"public_key": key}).to_string().as_bytes());
        let view = call("factory.status", "proof", &good).unwrap();
        assert_eq!(
            view,
            json!({"job":"proof","version":"v3","base":base,"head":head,"outcome":"pass","cleanup":"clear"})
        );
        assert_eq!(
            outcome("proof", &ask("v3", &base, &"d".repeat(40))),
            "invalid"
        );
        assert_eq!(outcome("proof", &ask("v4", &base, &head)), "invalid");
        assert!(call("factory.status", "proof", &ask("v3", "aaaa", &head)).is_err());
        let extra = json!({"receipt": {"version":"v3","base":base,"head":head,"public_key":key}});
        assert!(call("factory.status", "proof", &extra.to_string()).is_err());
        assert!(caller::with_caller(Some("alice".into()), || {
            call("factory.status", "proof", &good)
        })
        .is_err());

        write_private(
            &pin,
            json!({"public_key": "11".repeat(32)})
                .to_string()
                .as_bytes(),
        );
        assert_eq!(outcome("proof", &good), "invalid");
        write_private(&pin, json!({"public_key": key}).to_string().as_bytes());

        let job = dir.join("jobs/proof.json");
        let stored = job.with_extension("receipt");
        let saved = fs::read(&stored).unwrap();
        let mut tampered: Value = serde_json::from_slice(&saved).unwrap();
        tampered["signature"] = json!("00".repeat(64));
        write_private(&stored, tampered.to_string().as_bytes());
        assert_eq!(outcome("proof", &good), "invalid");
        write_private(&stored, &saved);

        let resign = |edit: &dyn Fn(&mut Value)| {
            let envelope: Value = serde_json::from_slice(&saved).unwrap();
            let mut payload: Value =
                serde_json::from_str(envelope["payload"].as_str().unwrap()).unwrap();
            edit(&mut payload);
            let payload = payload.to_string();
            let (signature, public_key) =
                super::super::evidence::sign_payload(&home, &payload).unwrap();
            let body =
                json!({"payload": payload, "signature": signature, "public_key": public_key});
            write_private(&stored, body.to_string().as_bytes());
        };
        resign(&|p| p["cleanup"] = json!("pending"));
        assert_eq!(outcome("proof", &good), "inconclusive");
        resign(&|p| p["head_archive"] = json!("0".repeat(64)));
        assert_eq!(outcome("proof", &good), "invalid");
        write_private(&stored, &saved);

        fs::copy(&job, dir.join("jobs/renamed.json")).unwrap();
        write_private(&dir.join("jobs/renamed.receipt"), &saved);
        assert_eq!(outcome("renamed", &good), "invalid");

        assert!(call("factory.artifacts", "proof", "manifest").is_err());
        assert!(call("factory.publish", "proof", &"0".repeat(64)).is_err());
        assert!(crate::factory::execute(
            &home,
            &bundle,
            "factory.install",
            Some("proof"),
            Some(CHECK)
        )
        .is_err());
        assert_eq!(call("factory.status", "proof", "").unwrap(), original);
        assert_eq!(fs::read(&stored).unwrap(), saved);

        for (mode, expected) in [("fail", "fail"), ("dirty", "inconclusive")] {
            let engine = start_engine(mode, None);
            let (root, home, bundle, dir, _) = job_fixture(&engine.sock);
            submit(&home, &bundle, &dir, "other", CHECK).unwrap();
            let (_, key) = super::super::evidence::sign_payload(&home, "pin").unwrap();
            write_private(
                &root.path().join("factory/verification/pins/operator.json"),
                json!({"public_key": key}).to_string().as_bytes(),
            );
            let view =
                super::super::execute(&home, &bundle, &dir, "factory.status", Some("other"), &good)
                    .unwrap();
            assert_eq!(view["outcome"], expected);
        }
    }

    #[test]
    fn uos_n04_check_lifecycle_keeps_identity_budget_and_deadline() {
        let engine = start_engine("pass", None);
        let (root, home, bundle, dir, _) = job_fixture(&engine.sock);
        edit_spec(root.path(), |spec| {
            spec["baseline_cache_seconds"] = json!(600);
            spec["max_attempts"] = json!(2);
        });
        let cold = submit(&home, &bundle, &dir, "cold", CHECK).unwrap();
        assert_public_check(&cold, "completed", json!(true));
        let cold_runs = creates(&engine);
        assert_eq!(submit(&home, &bundle, &dir, "cold", CHECK).unwrap(), cold);
        assert_eq!(creates(&engine), cold_runs);
        assert_eq!(
            submit(&home, &bundle, &dir, "cold", &CHECK.replace("v3", "v4")).unwrap_err(),
            "job_name_conflict"
        );
        let warm = submit(&home, &bundle, &dir, "warm", CHECK).unwrap();
        assert_public_check(&warm, "completed", json!(true));
        assert_eq!(creates(&engine) - cold_runs, cold_runs - 1);
        let spent = creates(&engine);
        let third = submit(&home, &bundle, &dir, "third", CHECK).unwrap();
        assert_eq!(third["verified"], false);
        assert_eq!(creates(&engine), spent);
        let request = parse_request(CHECK).unwrap();
        let (spec, _) = load(&home, &request, None).unwrap();
        let (_, _, ledger, _) = budget_paths(&home, &spec).unwrap();
        assert_eq!(read_ledger(&home, &ledger).unwrap().attempts.len(), 2);
        assert!(caller::with_caller(Some("alice".into()), || {
            super::super::execute(&home, &bundle, &dir, "factory.status", Some("cold"), "")
        })
        .is_err());

        edit_spec(root.path(), |spec| spec["change"] = json!(11));
        let queued = |name: &str| {
            let mut job = super::super::Job {
                path: dir.join(format!("jobs/{name}.json")),
                profile: crate::factory::managed::profile(&home).unwrap().1,
                fingerprint: String::new(),
                candidate: None,
                sandbox: String::new(),
                report: json!({"name": name, "status": "queued", "tool": "factory.submit",
                    "backend": "docker", "isolation": "container", "cleanup": "not_started",
                    "verification": true, "steps": []}),
            };
            bind_check(&home, &request, &mut job).unwrap();
            assert!(job.report["deadline_ms"].as_u64().unwrap() > super::super::now());
            job
        };
        let scoped = Isolation::Container.scope(&home);
        let mut expired = queued("expired");
        expired.report["deadline_ms"] = json!(1);
        let view = expired
            .run(
                &scoped,
                &bundle,
                &dir,
                super::super::Request::Check(request.clone()),
            )
            .unwrap();
        assert_eq!(view["status"], "failed");
        let mut changed = queued("changed");
        changed.profile = "0".repeat(64);
        let view = changed
            .run(
                &scoped,
                &bundle,
                &dir,
                super::super::Request::Check(request.clone()),
            )
            .unwrap();
        assert_eq!(view["status"], "failed");
        let mut cancelled = queued("cancelled");
        fs::write(cancelled.path.with_extension("cancel"), "1").unwrap();
        let view = cancelled
            .run(
                &scoped,
                &bundle,
                &dir,
                super::super::Request::Check(request.clone()),
            )
            .unwrap();
        assert_ne!(view["verified"], true);
        assert_eq!(creates(&engine), spent);

        edit_spec(root.path(), |spec| spec["isolation"] = json!("gvisor"));
        let strict = super::super::execute(
            &home,
            &bundle,
            &dir,
            "factory.onboard",
            Some("private-check"),
            &CHECK.replace("container", "gvisor"),
        )
        .unwrap();
        assert_eq!(strict["blocked"], json!(["missing_isolation"]));
        assert_eq!(creates(&engine), spent);

        let dirty = start_engine("dirty", None);
        let (_root, home, bundle, dir, _) = job_fixture(&dirty.sock);
        let view = submit(&home, &bundle, &dir, "dirty", CHECK).unwrap();
        assert_eq!(view["verified"], false);
        assert_eq!(view["cleanup"], "pending");

        let spec = parse_spec(&paired_spec(|_| {})).unwrap();
        let mut pair = Pair::new(&["fail"]);
        pair.output = "success".into();
        assert_eq!(
            run_isolated(&mut pair, &spec, "runtime").verdict,
            SuiteDecision::Fail
        );
    }

    #[test]
    fn uos_a09_supervisor_relays_only_inputs_and_trusts_the_driver_verdict() {
        let spec = parse_spec(&paired_spec(|_| {})).unwrap();
        let mut pair = Pair::new(&["next", "fail"]);
        let outcome = run_isolated(&mut pair, &spec, "runtime");
        assert_eq!(outcome.verdict, SuiteDecision::Fail);
        let candidate: Vec<_> = pair
            .received
            .iter()
            .filter(|(side, _)| side == "separate-candidate")
            .map(|(_, bytes)| bytes.as_str())
            .collect();
        assert_eq!(candidate, ["probe-0", "probe-1"]);
        assert!(pair
            .files
            .iter()
            .all(|(side, rev)| (rev == DRIVER_REV) == (side == "separate-driver")));
        assert!(pair
            .received
            .iter()
            .all(|(_, bytes)| !bytes.contains("DRIVER-ONLY-MARKER")));
        assert_eq!(outcome.created.len(), 6);
        assert_eq!(outcome.removed, outcome.created);

        let mut good = Pair::new(&["pass"]);
        assert_eq!(
            run_isolated(&mut good, &spec, "runtime").verdict,
            SuiteDecision::Pass
        );
        let mut endless = Pair::new(&[]);
        assert_eq!(
            run_isolated(&mut endless, &spec, "runtime").verdict,
            SuiteDecision::Inconclusive
        );
        assert_eq!(endless.received.len(), 9);
    }

    #[test]
    fn uos_a09_unsupported_pairs_and_failed_sides_are_declined_and_cleaned() {
        for protocol in ["browser", "library"] {
            assert!(
                parse_spec(&paired_spec(|s| s["driver"]["protocol"] = json!(protocol))).is_err()
            );
        }
        assert!(parse_spec(&paired_spec(|s| s["driver"]["source"] = s["head"].clone())).is_err());
        assert!(parse_spec(&paired_spec(|s| s["driver"]["mount"] = json!("/shared"))).is_err());
        assert!(parse_spec(&paired_spec(|s| s["driver"]["messages"] = json!(9))).is_err());
        let spec = parse_spec(&paired_spec(|_| {})).unwrap();

        let mut same = Pair::new(&["pass"]);
        same.same_id = true;
        let outcome = run_isolated(&mut same, &spec, "runtime");
        assert_ne!(outcome.verdict, SuiteDecision::Pass);
        assert!(same.received.is_empty());
        assert_eq!(outcome.removed, outcome.created);

        let mut large = Pair::new(&["pass"]);
        large.output = "x".repeat(65);
        assert_ne!(
            run_isolated(&mut large, &spec, "runtime").verdict,
            SuiteDecision::Pass
        );
        assert_eq!(large.received.len(), 2);

        let mut half = Pair::new(&["pass"]);
        half.fail_create = true;
        let outcome = run_isolated(&mut half, &spec, "runtime");
        assert_ne!(outcome.verdict, SuiteDecision::Pass);
        assert_eq!(outcome.removed, outcome.created);

        let mut stuck = Pair::new(&["pass"]);
        stuck.fail_remove = Some("separate-driver");
        let outcome = run_isolated(&mut stuck, &spec, "runtime");
        assert!(!outcome.cleanup_clear);
        assert_eq!(outcome.removed.len(), 5);
        assert_eq!(stuck.inner.live.len(), 1);

        let mut plain = Fixture::new();
        let outcome = run_isolated(&mut plain, &spec, "runtime");
        assert_ne!(outcome.verdict, SuiteDecision::Pass);
        assert_eq!(outcome.removed, outcome.created);

        let engine = start_engine("pass", None);
        let (root, home, bundle, dir, _) = job_fixture(&engine.sock);
        let archive = root
            .path()
            .join(format!("factory/sources/judge/{DRIVER_REV}.tar.gz"));
        fs::create_dir_all(archive.parent().unwrap()).unwrap();
        write_archive(&archive, "DRIVERMARK");
        let paired: Value = serde_json::from_str(&paired_spec(|_| {})).unwrap();
        edit_spec(root.path(), |value| {
            value["driver"] = paired["driver"].clone();
            value["driver"]["source"]["archive_sha256"] =
                json!(digest_hex(&fs::read(&archive).unwrap()));
        });
        let view = submit(&home, &bundle, &dir, "paired", CHECK).unwrap();
        assert_public_check(&view, "failed", json!(false));
        assert_eq!(view["cleanup"], "clear");
        assert_eq!(creates(&engine), 6);
    }
}
