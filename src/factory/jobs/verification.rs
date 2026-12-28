//! Pure acceptance rules over typed observations. Compiled under tests until a
//! later card connects this module to the production job path.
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
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
};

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
    Missing,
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

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct SourcePin {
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
    if req.isolation != Isolation::Container {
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
            || self.isolation != Isolation::Container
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
    for pin in [&spec.base, &spec.head] {
        if hash_archive(home, &pin.repo, &pin.revision)? != pin.archive_sha256 {
            return Err(unavailable());
        }
    }
    Ok((spec, digest))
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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct IsolatedOutcome {
    pub verdict: SuiteDecision,
    pub created: Vec<String>,
    pub removed: Vec<String>,
    pub checkpoints: Vec<String>,
    pub cleanup_clear: bool,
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
    };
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
    for (label, pin) in [("suite-base", &spec.base), ("suite-head", &spec.head)] {
        if step(driver, &mut checkpoints, label).is_err() {
            return failed(log, checkpoints);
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
    if driver.cancelled() || !log.cleanup_clear || log.created != log.removed {
        return failed(log, checkpoints);
    }
    IsolatedOutcome {
        verdict: decide_change(&project, &decisions),
        created: log.created,
        removed: log.removed,
        checkpoints,
        cleanup_clear: log.cleanup_clear,
    }
}

pub(super) struct ManagedDriver<'a> {
    home: &'a Home,
    bundle: &'a Bundle,
    dir: PathBuf,
    repo: String,
    base_revision: String,
    head_revision: String,
    profile: String,
    cancel: bool,
    projects: BTreeMap<String, crate::factory::managed::Project>,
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
            profile,
            cancel: false,
            projects: BTreeMap::new(),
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
        let project =
            crate::factory::managed::verification_project(self.home, &self.repo, revision, digest)?;
        let hash = crate::factory::managed::verification_prepare(
            self.home,
            self.bundle,
            &self.dir,
            sandbox,
            &project,
        )?;
        if hash != digest {
            return Err("source_changed".into());
        }
        self.projects.insert(sandbox.to_string(), project);
        Ok(())
    }
    fn suite(&mut self, sandbox: &str) -> Result<Vec<(String, String)>, String> {
        let project = self.projects.get(sandbox).ok_or("invalid_verification")?;
        let (output, status) =
            crate::factory::managed::verification_suite(self.home, &self.dir, sandbox, project)?;
        crate::factory::managed::suite_rows(&output, status)
    }
    fn watched_digest(&mut self, revision: &str) -> Result<String, String> {
        hash_archive(self.home, &self.repo, revision)
    }
    fn invoke(&mut self, sandbox: &str, entry: &str, input: &str) -> Result<String, String> {
        let project = self.projects.get(sandbox).ok_or("invalid_verification")?;
        crate::factory::managed::verification_case(
            self.home, &self.dir, sandbox, project, entry, input,
        )
    }
    fn remove(&mut self, sandbox: &str) -> Result<(), String> {
        self.projects.remove(sandbox);
        crate::factory::managed::verification_remove(&self.dir, sandbox)
    }
    fn cancelled(&self) -> bool {
        self.cancel
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            "dependency_sha256": "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee",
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
        let spec = parse_spec(&sample_spec()).unwrap();
        let (_root, home) = receipt_home();
        let pass = sample_receipt(&spec, "pass", "clear");
        let (payload, signature, public_key) = persist_receipt(&home, &pass).unwrap();
        assert_eq!(
            verify_receipt(&home, &payload, &signature, &public_key, &pass).unwrap(),
            SuiteDecision::Pass
        );
        assert!(!payload.contains("2 3"));
        assert!(!payload.contains("42"));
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
}
