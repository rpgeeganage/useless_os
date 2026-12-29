//! Device-owned sandbox lifecycle. One fresh sandbox per source build.
//! A project never becomes a host executable or accepts a caller command.
mod inline;
pub(super) mod session;
pub(super) mod workspace;
use super::openshell::{Gateway, POLICY, ROOT};
use super::{digest, error, name_of, Installed, Source, MAX_TEXT};
use crate::{bundle::Bundle, caller, paths, state::Home};
pub(super) use inline::Inline;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

const PYTHON_TEST: &str = r#"import pathlib, sys, unittest
if not pathlib.Path('worker.py').is_file():
    sys.exit('missing worker.py')
results = unittest.TextTestRunner().run(unittest.defaultTestLoader.discover('.'))
if results.testsRun <= len(results.skipped):
    sys.exit('no tests executed')
sys.exit(0 if results.wasSuccessful() else 1)
"#;

const UNITTEST: &str = r#"import sys, unittest
results = unittest.TextTestRunner().run(unittest.defaultTestLoader.discover('.'))
if results.testsRun <= len(results.skipped):
    sys.exit('no tests executed')
print(results.testsRun, 'tests,', len(results.skipped), 'skipped')
sys.exit(0 if results.wasSuccessful() else 1)
"#;

const MAX_SOURCE: u64 = 24 * 1024 * 1024;
#[cfg(test)]
const VERIFIER_ENTRY_CHECK: &str = "import pathlib,sys; p=pathlib.Path(sys.argv[1]); sys.exit(0 if p.is_file() and not p.is_symlink() else 1)";

#[cfg(test)]
pub(super) fn verifier_entry(entry: &str) -> Result<&str, String> {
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

#[cfg(test)]
pub(super) fn verifier_argv(entry: &str, backend: Backend) -> Result<[&str; 4], String> {
    if !matches!(backend, Backend::Docker | Backend::Kata | Backend::Gvisor) {
        return Err("invalid_verification".into());
    }
    let entry = verifier_entry(entry)?;
    Ok(["python3", "-E", "-s", entry])
}

#[cfg(test)]
pub(super) fn run_verifier_cli(
    engine: &dyn Engine,
    sandbox: &str,
    cwd: &str,
    backend: Backend,
    entry: &str,
    input: &str,
) -> Result<String, String> {
    let argv = verifier_argv(entry, backend)?;
    engine
        .exec(
            sandbox,
            cwd,
            &["python3", "-I", "-S", "-c", VERIFIER_ENTRY_CHECK, entry],
            None,
        )
        .map_err(|_| "invalid_verification")?;
    engine
        .exec(sandbox, cwd, &argv, Some(input))
        .map_err(|_| "invalid_verification".into())
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Builder {
    Python,
    Make,
    Rust,
    Go,
    Node,
}

const BUILDERS: &[&str] = &["python", "make", "rust", "go", "node"];

pub(super) trait Engine {
    fn capture(&self, _cwd: &str, _path: &str) -> Result<Vec<u8>, String> {
        Err("cache_unavailable".into())
    }
    fn check(&self) -> Result<(), String>;
    fn create(&self, name: &str, image: &str, ttl: u64) -> Result<Value, String>;
    fn get(&self, name: &str) -> Result<Option<Value>, String>;
    fn remove(&self, name: &str) -> Result<bool, String>;
    fn upload(&self, name: &str, source: &Path, destination: &str) -> Result<(), String>;
    fn exec(
        &self,
        name: &str,
        cwd: &str,
        argv: &[&str],
        task: Option<&str>,
    ) -> Result<String, String>;
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub(super) enum Backend {
    #[default]
    Openshell,
    Docker,
    Kata,
    Gvisor,
}
impl Backend {
    fn is_openshell(&self) -> bool {
        *self == Self::Openshell
    }
    fn client<'a>(self, gateway: &'a str, id: Option<&'a str>) -> Box<dyn Engine + 'a> {
        self.client_with(gateway, id, super::docker::Resources::default())
    }
    fn client_with<'a>(
        self,
        gateway: &'a str,
        id: Option<&'a str>,
        resources: super::docker::Resources,
    ) -> Box<dyn Engine + 'a> {
        match self {
            Self::Openshell => Box::new(Gateway(gateway)),
            Self::Docker | Self::Kata | Self::Gvisor => Box::new(super::docker::Docker {
                backend: self,
                socket: gateway,
                id,
                resources,
            }),
        }
    }
    fn cli(self) -> Result<(), String> {
        let name = match self {
            Self::Openshell => "openshell",
            Self::Docker | Self::Kata | Self::Gvisor => "docker",
        };
        super::executable(name)
            .map(|_| ())
            .ok_or_else(|| format!("{name}_cli_missing"))
    }
}
pub(super) fn backend(home: &Home) -> Result<Backend, String> {
    Ok(config(home)?.backend)
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Project {
    pub(super) repo: String,
    pub(super) revision: String,
    pub(in crate::factory) backend: Backend,
    build: Builder,
    #[serde(default)]
    pub(super) subdir: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::factory) archive_sha256: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Inspection {
    #[serde(default)]
    pub(super) isolation: super::Isolation,
    repo: String,
    revision: String,
    #[serde(default)]
    subdir: String,
    build: Option<Builder>,
}

impl Inspection {
    pub(super) fn project(&self, home: &Home) -> Result<Project, String> {
        Ok(Project {
            archive_sha256: None,
            repo: self.repo.clone(),
            revision: self.revision.clone(),
            subdir: self.subdir.clone(),
            backend: backend(home)?,
            build: self.build.clone().unwrap_or(Builder::Python),
        })
    }
    pub(super) fn inspect(
        &self,
        home: &Home,
        bundle: &Bundle,
        dir: &Path,
        name: &str,
    ) -> Result<Value, String> {
        let mut project = self.project(home)?;
        let temp = tempfile::tempdir().map_err(error)?;
        let archive = temp.path().join("source.tar.gz");
        let hash = project.snapshot(home, bundle, &archive)?;
        let workspace = workspace::Workspace::open(home, dir, name, &project)?;
        workspace.prepare(&archive, &[], &Default::default(), &[])?;
        let inventory = workspace.inventory(false)?;
        let mut plan = workspace.survey("survey", json!(self.build))?;
        plan["source_sha256"] = json!(hash);
        let mut choices = Vec::new();
        if plan["builder"].is_null() {
            if let Some(builders) = plan["detected"].as_array() {
                for builder in builders {
                    choices.push(
                        json!({"repo":self.repo,"revision":self.revision,"subdir":self.subdir,
                        "build":builder,"isolation":self.isolation}),
                    );
                }
            }
        }
        for sub in plan["projects"].as_array().into_iter().flatten() {
            let Some(path) = sub["subdir"].as_str() else {
                continue;
            };
            let path = if self.subdir.is_empty() {
                path.to_owned()
            } else {
                format!("{}/{path}", self.subdir)
            };
            if path.len() > 240 || !path.split('/').all(valid_part) {
                continue;
            }
            for builder in sub["builders"].as_array().into_iter().flatten() {
                choices.push(
                    json!({"repo":self.repo,"revision":self.revision,"subdir":path,
                    "build":builder,"isolation":self.isolation}),
                );
            }
        }
        choices.truncate(12);
        plan["prepare_options"] = json!(choices);
        project.archive_sha256 = Some(hash);
        if let Some(build) = plan["builder"].as_str() {
            project.build = serde_json::from_value(json!(build)).map_err(error)?;
            plan["source"] = json!(project);
            plan["commands"] = json!({"build":project.command("factory.build"),"test":project.command("factory.test"),"run":project.command("factory.run")});
            plan["pipeline"] = json!({"apiVersion":"useless.os/v1alpha1","kind":"SoftwareFactory",
                "spec":{"source":project,"editable":plan["editable"],"pinnedFiles":inventory["sources"],"holdouts":[]}});
        }
        plan["inventory"] = inventory;
        Ok(plan)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    #[serde(default, skip_serializing_if = "Backend::is_openshell")]
    backend: Backend,
    #[serde(default)]
    gateway: String,
    image: String,
    #[serde(default)]
    repositories: Vec<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    inline_python: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    inline_languages: Vec<inline::Language>,
    #[serde(default, skip_serializing_if = "is_false")]
    sessions: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    generate_python: bool,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    wheels: std::collections::BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    packs: std::collections::BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "is_false")]
    require_rootless: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    daemon_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    queue_wait_s: Option<u64>,
    #[serde(default, skip_serializing_if = "super::docker::Resources::is_default")]
    resources: super::docker::Resources,
}

#[derive(Serialize, Deserialize)]
struct Environment {
    #[serde(default)]
    backend: Backend,
    sandbox: String,
    id: Option<String>,
    gateway: String,
    config: String,
    project: Option<Project>,
    source_sha256: Option<String>,
    phase: Phase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    session: Option<session::Lease>,
    #[serde(default, skip_serializing_if = "super::docker::Resources::is_default")]
    resources: super::docker::Resources,
}

#[derive(Serialize, Deserialize, Copy, Clone, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Provisioning,
    Empty,
    Building,
    Built,
    Testing,
    Passed,
    Failed,
    Removing,
}

fn is_false(flag: &bool) -> bool {
    !*flag
}

fn config(home: &Home) -> Result<Config, String> {
    use super::Isolation;
    let (required, file) = match home.factory_isolation {
        Isolation::Managed => return default_config(home),
        Isolation::Container => (Backend::Docker, "factory/runtimes/docker.json"),
        Isolation::Gateway => (Backend::Openshell, "factory/runtimes/openshell.json"),
        Isolation::Gvisor => (Backend::Gvisor, "factory/runtimes/gvisor.json"),
        Isolation::Microvm => (Backend::Kata, "factory/runtimes/kata.json"),
    };
    // Explicit requirements never substitute another engine or inherit its permissions.
    match default_config(home) {
        Ok(cfg) if cfg.backend == required => return Ok(cfg),
        Err(reason) if reason != "runtime_not_configured" => return Err(reason),
        _ => {}
    }
    let path = Path::new(file);
    if !paths::confined_join(&home.root, path)?
        .try_exists()
        .map_err(error)?
    {
        return Err("isolation_unavailable".into());
    }
    let file = paths::open_read(&home.root, path).map_err(|_| "invalid_runtime_config")?;
    let cfg = parse_config(file, true)?;
    if cfg.backend != required {
        return Err("isolation_backend_mismatch".into());
    }
    Ok(cfg)
}

fn default_config(home: &Home) -> Result<Config, String> {
    let path = Path::new("factory/runtime.json");
    let current = paths::confined_join(&home.root, path)?
        .try_exists()
        .map_err(error)?;
    let file = if current {
        paths::open_read(&home.root, path).map_err(|_| "invalid_runtime_config")?
    } else {
        let legacy = Path::new("factory/openshell.json");
        if !paths::confined_join(&home.root, legacy)?
            .try_exists()
            .map_err(error)?
        {
            return Err("runtime_not_configured".into());
        }
        paths::open_read(&home.root, legacy).map_err(|_| "invalid_openshell_config")?
    };
    parse_config(file, current)
}

fn parse_config(file: fs::File, current: bool) -> Result<Config, String> {
    let invalid = if current {
        "invalid_runtime_config"
    } else {
        "invalid_openshell_config"
    };
    let mut cfg: Config =
        serde_json::from_reader(file.take(MAX_TEXT as u64)).map_err(|_| invalid)?;
    if cfg.backend != Backend::Openshell {
        if !current {
            return Err(invalid.into());
        }
        if cfg.gateway.is_empty() {
            if cfg.require_rootless {
                return Err(invalid.into());
            }
            cfg.gateway = "/var/run/docker.sock".into();
        }
        if cfg.require_rootless && cfg.gateway == "/var/run/docker.sock" {
            return Err("rootless_socket_required".into());
        }
        if cfg.require_rootless
            && cfg
                .daemon_id
                .as_deref()
                .is_none_or(|id| id.is_empty() || id.contains(char::is_whitespace))
        {
            return Err("daemon_identity_required".into());
        }
        if !Path::new(&cfg.gateway).is_absolute() || cfg.gateway.contains(['\0', '\n', '\r']) {
            return Err(invalid.into());
        }
    }
    if (cfg.backend == Backend::Openshell && name_of(Some(&cfg.gateway)).is_err())
        || cfg.image.is_empty()
        || cfg.image.starts_with('-')
        || cfg.image.contains(char::is_whitespace)
        || (cfg.repositories.is_empty() && !cfg.inline_python && cfg.inline_languages.is_empty())
        || cfg.inline_languages.len() > 3
        || (cfg.generate_python && !cfg.inline_python)
        || cfg.packs.len() > 12
        || cfg.packs.iter().any(|(key, hash)| {
            let digest = |s: &str| {
                s.len() == 64
                    && s.bytes()
                        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            };
            !digest(hash)
                || !key.split_once(':').is_some_and(|(kind, pin)| {
                    matches!(kind, "rust" | "node" | "go" | "make") && digest(pin)
                })
        })
        || cfg
            .queue_wait_s
            .is_some_and(|value| !(60..=3600).contains(&value))
        || cfg.resources.validate().is_err()
        || (cfg.backend == Backend::Openshell && !cfg.resources.is_default())
        || cfg.wheels.len() > 12
        || cfg.wheels.iter().any(|(pin, hash)| {
            pin.len() > 168
                || !pin.contains("==")
                || hash.len() != 64
                || !hash
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        })
    {
        return Err(invalid.into());
    }
    Ok(cfg)
}

fn cfg_flags(resources: &super::docker::Resources) -> String {
    if resources.is_default() {
        super::docker::PROFILE.join(" ")
    } else {
        resources.flags().join(" ")
    }
}

impl Config {
    fn fingerprint(&self) -> Result<String, String> {
        let mut hash = Sha256::new();
        hash.update(serde_json::to_vec(self).map_err(error)?);
        match self.backend {
            Backend::Openshell => hash.update(POLICY.as_bytes()),
            Backend::Docker | Backend::Kata | Backend::Gvisor => {
                hash.update(cfg_flags(&self.resources).as_bytes())
            }
        }
        Ok(hex::encode(hash.finalize()))
    }
    fn approves(&self, repo: &str) -> bool {
        self.repositories
            .iter()
            .any(|r| r == repo || (r == "https://github.com/*" && github_path(repo).is_some()))
    }
}

pub(super) fn github_path(repo: &str) -> Option<&str> {
    let path = repo.strip_prefix("https://github.com/")?;
    let (owner, project) = path.split_once('/')?;
    if !valid_part(owner) || !valid_part(project) || project.ends_with(".git") {
        return None;
    }
    Some(path)
}

pub(super) fn valid_part(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && !matches!(s, "." | "..")
        && !s.starts_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

pub(super) fn lookup(home: &Home, repo: &str) -> Option<Value> {
    let cfg = config(home).ok()?;
    if !cfg.approves(repo) {
        return None;
    }
    Some(
        json!({"status":"revision_required","repo":repo,"backend":cfg.backend,"build":BUILDERS,
        "next":"Plan again with repo, full revision, the returned backend, build, and optional subdir."}),
    )
}

impl Project {
    // Only fetch public GitHub tarballs at an exact revision. All other
    // source input must be staged by a device maintainer outside workspaces.
    fn validate(
        &self,
        home: &Home,
        cfg: &Config,
        bundle: &Bundle,
    ) -> Result<Option<PathBuf>, String> {
        self.validate_source(home, cfg, bundle, false)
    }
    pub(super) fn validate_saved(&self, home: &Home, bundle: &Bundle) -> Result<(), String> {
        self.validate_source(home, &config(home)?, bundle, true)?;
        self.backend.cli()
    }
    fn validate_source(
        &self,
        home: &Home,
        cfg: &Config,
        bundle: &Bundle,
        saved: bool,
    ) -> Result<Option<PathBuf>, String> {
        if self.archive_sha256.as_ref().is_some_and(|h| {
            h.len() != 64
                || !h
                    .bytes()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        }) {
            return Err("invalid_archive_digest".into());
        }
        if self.backend != cfg.backend {
            return Err("backend_mismatch".into());
        }
        if self.revision.len() != 40
            || !self
                .revision
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err("full_lowercase_git_revision_required".into());
        }
        if self.subdir.len() > 240
            || (!self.subdir.is_empty() && !self.subdir.split('/').all(valid_part))
        {
            return Err("invalid_project_subdirectory".into());
        }
        if !cfg.approves(&self.repo) {
            return Err("approval_required".into());
        }
        if let Some(alias) = self.repo.strip_prefix("local:") {
            name_of(Some(alias))?;
            if saved {
                return Ok(None);
            }
            let path = paths::confined_join(
                &home.root,
                Path::new(&format!("factory/sources/{alias}/{}.tar.gz", self.revision)),
            )?;
            if !path.is_file() || fs::metadata(&path).map_err(error)?.len() > MAX_SOURCE {
                return Err("archive_unavailable".into());
            }
            return Ok(Some(path));
        }
        if github_path(&self.repo).is_none() {
            return Err("invalid_repository".into());
        }
        if !bundle.policy.allows("net.fetch") || !bundle.policy.allows_host("codeload.github.com") {
            return Err("repository_network_denied".into());
        }
        Ok(None)
    }

    fn stage(&self, local: Option<PathBuf>, dest: &Path) -> Result<String, String> {
        if let Some(path) = local {
            let mut file = fs::File::open(path).map_err(error)?.take(MAX_SOURCE + 1);
            std::io::copy(&mut file, &mut fs::File::create(dest).map_err(error)?).map_err(error)?;
        } else {
            let repo = github_path(&self.repo).ok_or("invalid_repository")?;
            let mut cmd = Command::new("curl");
            cmd.env_clear()
                .env("PATH", "/usr/bin:/bin")
                .args([
                    "--disable",
                    "--silent",
                    "--fail",
                    "--proto",
                    "=https",
                    "--max-time",
                    "45",
                    "--max-filesize",
                    &MAX_SOURCE.to_string(),
                    "--output",
                ])
                .arg(dest)
                .arg(format!(
                    "https://codeload.github.com/{repo}/tar.gz/{}",
                    self.revision
                ));
            crate::process::run_with_input(cmd, Duration::from_secs(48), 1024, Stdio::null())
                .map_err(|_| "repository_fetch_failed")?;
        }
        if !(1..=MAX_SOURCE).contains(&fs::metadata(dest).map_err(error)?.len()) {
            return Err("archive_size_invalid".into());
        }
        let actual = digest(dest)?;
        if self.archive_sha256.as_ref().is_some_and(|h| h != &actual) {
            return Err("source_changed".into());
        }
        Ok(actual)
    }

    fn cwd(&self) -> String {
        if self.subdir.is_empty() {
            ROOT.into()
        } else {
            format!("{ROOT}/{}", self.subdir)
        }
    }
    pub(in crate::factory) fn build_name(&self) -> Value {
        json!(self.build)
    }
    fn output(&self) -> &'static str {
        match self.build {
            Builder::Python => "worker.py",
            Builder::Make | Builder::Go => "worker",
            Builder::Rust => "target/debug/worker",
            Builder::Node => "worker.js",
        }
    }
    fn command(&self, action: &str) -> &'static [&'static str] {
        match (&self.build, action) {
            (Builder::Python, "factory.build") => {
                &["python3", "-E", "-s", "-m", "compileall", "-q", "."]
            }
            (Builder::Python, "factory.test") => &["python3", "-E", "-s", "-c", PYTHON_TEST],
            (Builder::Python, "factory.run") => &["python3", "-E", "-s", "worker.py"],
            (Builder::Make, "factory.build") => &["make", "build"],
            (Builder::Make, "factory.test") => &["make", "test"],
            (Builder::Rust, "factory.build") => &[
                "env",
                "CARGO_HOME=/tmp/cargo",
                "CARGO_INCREMENTAL=0",
                "CARGO_PROFILE_DEV_DEBUG=0",
                "cargo",
                "build",
                "--frozen",
                "-j1",
                "--bin",
                "worker",
            ],
            (Builder::Rust, "factory.test") => &[
                "env",
                "CARGO_HOME=/tmp/cargo",
                "CARGO_INCREMENTAL=0",
                "CARGO_PROFILE_DEV_DEBUG=0",
                "cargo",
                "test",
                "--frozen",
                "-j1",
            ],
            (Builder::Rust, "factory.run") => &["./target/debug/worker"],
            (Builder::Go, "factory.build") => &[
                "env",
                "GOCACHE=/tmp/go-cache",
                "GOPATH=/tmp/go",
                "GOTMPDIR=/workspace",
                "GOTOOLCHAIN=local",
                "GOPROXY=off",
                "CGO_ENABLED=0",
                "go",
                "build",
                "-p=1",
                "-buildvcs=false",
                "-o",
                "worker",
                ".",
            ],
            (Builder::Go, "factory.test") => &[
                "env",
                "GOCACHE=/tmp/go-cache",
                "GOPATH=/tmp/go",
                "GOTMPDIR=/workspace",
                "GOTOOLCHAIN=local",
                "GOPROXY=off",
                "CGO_ENABLED=0",
                "go",
                "test",
                "-p=1",
                "-count=1",
                "./...",
            ],
            (Builder::Node, "factory.build") => &["node", "--check", "worker.js"],
            (Builder::Node, "factory.test") => &["node", "--test", "test_worker.js"],
            (Builder::Node, "factory.run") => &["node", "worker.js"],
            (Builder::Make | Builder::Go, "factory.run") => &["./worker"],
            _ => unreachable!(),
        }
    }
}

fn state_path(dir: &Path, name: &str) -> Result<PathBuf, String> {
    paths::confined_join(dir, Path::new(&format!("{name}.box")))
}
fn read(path: &Path) -> Result<Environment, String> {
    serde_json::from_slice(&fs::read(path).map_err(|_| "sandbox_not_registered")?)
        .map_err(|_| "invalid_sandbox_record".into())
}
impl Environment {
    fn client(&self) -> Box<dyn Engine + '_> {
        self.backend
            .client_with(&self.gateway, self.id.as_deref(), self.resources.clone())
    }
    fn save(&self, path: &Path) -> Result<(), String> {
        crate::state::write_private(path, &serde_json::to_string(self).map_err(error)?)
            .map_err(error)
    }
    fn check(&self, info: &Value) -> Result<(), String> {
        if self.id.as_deref().is_none() || self.id.as_deref() != info["id"].as_str() {
            return Err("sandbox_identity_changed".into());
        }
        if info["phase"] != "Ready" {
            return Err("sandbox_not_ready".into());
        }
        if self.backend != Backend::Openshell {
            if self.backend == Backend::Kata && info["host"]["Runtime"] != "kata" {
                return Err("kata_runtime_required".into());
            }
            if self.backend == Backend::Gvisor && info["host"]["Runtime"] != "runsc" {
                return Err("gvisor_runtime_required".into());
            }
            return if self.resources.is_default() {
                super::docker::verify(info)
            } else {
                super::docker::verify_profile(info, &self.resources)
            };
        }
        let policy = &info["policy"];
        let files = &policy["filesystem_policy"];
        if policy["landlock"]["compatibility"] != "hard_requirement"
            || files["include_workdir"] != true
            || files["read_write"] != json!(["/tmp", "/dev/null"])
            || files["read_only"]
                != json!(["/bin", "/usr", "/lib", "/proc", "/dev/urandom", "/etc"])
            || !policy["network_policies"].is_null()
                && !policy["network_policies"]
                    .as_object()
                    .is_some_and(|o| o.is_empty())
        {
            return Err("sandbox_policy_changed".into());
        }
        Ok(())
    }

    fn verify(&self, cfg: &Config) -> Result<(), String> {
        if self.backend != cfg.backend
            || self.config != cfg.fingerprint()?
            || self.gateway != cfg.gateway
        {
            return Err("sandbox_configuration_changed".into());
        }
        let gateway = self.client();
        gateway.check()?;
        if cfg.require_rootless {
            super::docker::require_rootless(&cfg.gateway, cfg.daemon_id.as_deref().unwrap_or(""))?;
        }
        self.check(&gateway.get(&self.sandbox)?.ok_or("sandbox_missing")?)
    }
    fn summary(&self, name: &str) -> Value {
        json!({"name":name,"backend":self.backend,"session":self.session.as_ref().map(|lease|lease.summary(name)),"phase":self.phase,"project":self.project,"source_sha256":self.source_sha256,
        "next":match self.phase {
            Phase::Empty=>"factory.build",
            Phase::Built=>"factory.test",
            Phase::Passed=>"factory.install",
            Phase::Failed|Phase::Removing=>"sandbox.remove",
            _=>"sandbox.status",
        }})
    }
}

pub(super) fn plan(
    home: &Home,
    bundle: &Bundle,
    dir: &Path,
    name: &str,
    project: Project,
) -> Result<(Value, Option<Installed>), String> {
    let cfg = config(home)?;
    crate::capacity::allows(home, "factory.build")?;
    project.validate(home, &cfg, bundle)?;
    let path = state_path(dir, name)?;
    if !path.exists() {
        return Ok((
            json!({"name":name,"status":"sandbox_required","next":"sandbox.create","source":project}),
            None,
        ));
    }
    let env = read(&path)?;
    if env.project.as_ref().is_some_and(|p| p != &project) {
        return Err("different_sandbox_source".into());
    }
    if env.phase != Phase::Passed {
        let mut result = env.summary(name);
        result["status"] = json!("build_incomplete");
        return Ok((result, None));
    }
    env.verify(&cfg)?;
    if env.project.as_ref() != Some(&project) {
        return Err("different_sandbox_source".into());
    }
    Ok((
        json!({"status":"ready","name":name,"backend":env.backend,"kind":"project","next":"factory.install","source_sha256":env.source_sha256}),
        Some(Installed {
            source: Source::Project(project),
            approval: env.id,
        }),
    ))
}

pub(super) fn run(
    home: &Home,
    dir: &Path,
    name: &str,
    project: &Project,
    approved: Option<&str>,
    text: &str,
) -> Result<Value, String> {
    crate::capacity::allows(home, "factory.build")?;
    let env = read(&state_path(dir, name)?)?;
    if env.id.as_deref() != approved
        || env.phase != Phase::Passed
        || env.project.as_ref() != Some(project)
    {
        return Err("tested_sandbox_required".into());
    }
    env.verify(&config(home)?)?;
    let mut result = env.summary(name);
    result["next"] = json!("factory.run");
    match env.client().exec(
        &env.sandbox,
        &project.cwd(),
        project.command("factory.run"),
        Some(text),
    ) {
        Ok(output) => {
            result["status"] = json!("completed");
            result["output"] = json!(output);
        }
        Err(message) => {
            result["status"] = json!("failed");
            result["error"] = json!(message);
        }
    }
    Ok(result)
}

pub(super) fn dependency_digest(wheels: &std::collections::BTreeMap<String, String>) -> String {
    let mut encoded = String::new();
    for (pin, hash) in wheels {
        encoded.push_str(pin);
        encoded.push('=');
        encoded.push_str(hash);
        encoded.push('\n');
    }
    hex::encode(Sha256::digest(encoded.as_bytes()))
}

fn approved_pin(pin: &str) -> bool {
    pin.split_once("==").is_some_and(|(name, version)| {
        !name.is_empty()
            && !version.is_empty()
            && !pin.contains("://")
            && !pin.contains('/')
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    })
}

pub(super) fn verify_wheels(home: &Home, expected_digest: &str) -> Result<(), String> {
    let pins = config(home)?.wheels.into_keys().collect::<Vec<_>>();
    approve_dependencies(home, &pins, expected_digest).map(|_| ())
}

/// Check the pins declared by every archive before any sandbox runs project tests.
pub(super) fn verify_declared_dependencies(
    home: &Home,
    archives: &[std::path::PathBuf],
) -> Result<(), String> {
    let pins = config(home)?.wheels.into_keys().collect::<Vec<_>>();
    let pins = serde_json::to_string(&pins).map_err(|_| "verification_unavailable")?;
    let script = concat!(
        "import json,sys,tarfile,tempfile\nfrom pathlib import Path\n",
        "scope={'__name__':'survey'}\nexec(",
        "open(sys.argv[1],encoding='utf8').read(),scope)\n",
        "expected=sorted(json.loads(sys.argv[2]))\n",
        "for archive in sys.argv[3:]:\n",
        "    with tempfile.TemporaryDirectory() as folder, tarfile.open(archive,'r:gz') as src:\n",
        "        root=Path(folder)\n",
        "        for index,member in enumerate(src):\n",
        "            if index>=10000: raise SystemExit(2)\n",
        "            parts=member.name.rstrip('/').split('/')\n",
        "            if parts[1:]!=['requirements.txt']: continue\n",
        "            if not member.isfile() or member.size>65536: raise SystemExit(2)\n",
        "            with (root/'requirements.txt').open('xb') as out: out.write(src.extractfile(member).read())\n",
        "        found,errors=scope['pins'](root)\n",
        "        if errors or [f'{n}=={v}' for n,v in found]!=expected: raise SystemExit(2)\n",
        "print('declared')\n",
    );
    let mut survey = tempfile::NamedTempFile::new().map_err(|_| "verification_unavailable")?;
    std::io::Write::write_all(&mut survey, include_bytes!("managed/survey.py"))
        .map_err(|_| "verification_unavailable")?;
    let mut cmd = std::process::Command::new("python3");
    cmd.args(["-I", "-S", "-c", script])
        .arg(survey.path())
        .arg(pins)
        .args(archives);
    let output = crate::process::run_with_input(
        cmd,
        std::time::Duration::from_secs(10),
        64,
        std::process::Stdio::null(),
    )
    .map_err(|_| "verification_unavailable")?;
    if output.trim() != "declared" {
        return Err("verification_unavailable".into());
    }
    Ok(())
}

pub(super) fn approve_dependencies(
    home: &Home,
    required: &[String],
    expected_digest: &str,
) -> Result<String, String> {
    let wheels = config(home)?.wheels;
    if wheels.keys().any(|pin| !approved_pin(pin)) {
        return Err("verification_unavailable".into());
    }
    let digest = dependency_digest(&wheels);
    if digest != expected_digest || required.len() != wheels.len() {
        return Err("verification_unavailable".into());
    }
    let mut total = 0_u64;
    for pin in required {
        if pin.contains("://")
            || pin.contains("git+")
            || !approved_pin(pin)
            || !wheels.contains_key(pin)
        {
            return Err("verification_unavailable".into());
        }
        let hash = &wheels[pin];
        let path =
            paths::confined_join(&home.root, Path::new(&format!("factory/wheels/{hash}.whl")))
                .map_err(|_| "verification_unavailable")?;
        let meta = fs::symlink_metadata(&path).map_err(|_| "verification_unavailable")?;
        total = total.saturating_add(meta.len());
        if !meta.is_file() || total > 16 * 1024 * 1024 {
            return Err("verification_unavailable".into());
        }
        if super::digest(&path).map_err(|_| "verification_unavailable")? != *hash {
            return Err("verification_unavailable".into());
        }
    }
    Ok(digest)
}

#[cfg(test)]
#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct SuiteReport {
    suite: String,
    tests: Vec<SuiteCase>,
    completed: usize,
    discovered: usize,
    stopped: bool,
    status: i32,
}

#[cfg(test)]
#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct SuiteCase {
    id: String,
    result: String,
}

#[cfg(test)]
pub(super) fn parse_suite_report(output: &str, exit_status: i32) -> Result<SuiteReport, String> {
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
    let report: SuiteReport = serde_json::from_str(line).map_err(|_| "invalid_verification")?;
    let mut previous = "";
    let mut failed = false;
    for case in &report.tests {
        if case.id.is_empty()
            || case.id.len() > 300
            || case.id.as_str() <= previous
            || case.id.chars().any(|c| c.is_control())
            || !matches!(case.result.as_str(), "pass" | "fail" | "error" | "skip")
        {
            return Err("invalid_verification".into());
        }
        failed |= matches!(case.result.as_str(), "fail" | "error");
        previous = case.id.as_str();
    }
    if report.suite != "unittest"
        || report.tests.is_empty()
        || report.completed != report.tests.len()
        || report.discovered != report.completed
        || report.stopped
        || !matches!(report.status, 0 | 1)
        || report.status != exit_status
        || failed != (exit_status != 0)
    {
        return Err("invalid_verification".into());
    }
    Ok(report)
}

#[cfg(test)]
pub(super) fn collect_suite_report(
    engine: &dyn Engine,
    sandbox: &str,
    cwd: &str,
    exit_status: i32,
) -> Result<SuiteReport, String> {
    let command = workspace::verification_suite_command();
    let output = match engine.exec(sandbox, cwd, &command, None) {
        Ok(output) if exit_status == 0 => output,
        Err(output) if exit_status != 0 => output,
        _ => return Err("invalid_verification".into()),
    };
    parse_suite_report(&output, exit_status)
}

#[cfg(test)]
pub(super) fn suite_rows(output: &str, status: i32) -> Result<Vec<(String, String)>, String> {
    let report = parse_suite_report(output, status)?;
    Ok(report
        .tests
        .into_iter()
        .map(|case| (case.id, case.result))
        .collect())
}

#[cfg(test)]
pub(super) fn verification_project(
    home: &Home,
    repo: &str,
    revision: &str,
    digest: &str,
) -> Result<Project, String> {
    let cfg = config(home)?;
    let repo = if repo.starts_with("local:") || github_path(repo).is_some() {
        repo.to_string()
    } else {
        format!("local:{repo}")
    };
    Ok(Project {
        repo,
        revision: revision.into(),
        backend: cfg.backend,
        build: Builder::Python,
        subdir: String::new(),
        archive_sha256: Some(digest.into()),
    })
}

#[cfg(test)]
pub(super) fn verification_prepare(
    home: &Home,
    bundle: &Bundle,
    dir: &Path,
    name: &str,
    project: &Project,
) -> Result<String, String> {
    let temp = tempfile::tempdir().map_err(error)?;
    let archive = temp.path().join("source.tar.gz");
    let hash = project.snapshot(home, bundle, &archive)?;
    workspace::Workspace::open(home, dir, name, project)?.prepare(
        &archive,
        &[],
        &Default::default(),
        &[],
    )?;
    Ok(hash)
}

#[cfg(test)]
pub(super) fn verification_suite(
    home: &Home,
    dir: &Path,
    name: &str,
    project: &Project,
) -> Result<(String, i32), String> {
    workspace::Workspace::open(home, dir, name, project)?.run_verification_suite()
}

#[cfg(test)]
pub(super) fn verification_case(
    home: &Home,
    dir: &Path,
    name: &str,
    project: &Project,
    entry: &str,
    input: &str,
) -> Result<String, String> {
    let backend = config(home)?.backend;
    workspace::Workspace::open(home, dir, name, project)?
        .run_verification_case(backend, entry, input)
}

#[cfg(test)]
pub(super) fn verification_remove(dir: &Path, name: &str) -> Result<(), String> {
    let path = state_path(dir, name)?;
    if !path.exists() {
        return Ok(());
    }
    let result = remove(dir, &path, name, read(&path)?)?;
    if result["status"] == "removed" {
        Ok(())
    } else {
        Err("cleanup_pending".into())
    }
}

pub(super) fn dependency_pins(home: &Home) -> Result<Vec<String>, String> {
    let cfg = config(home)?;
    Ok(cfg
        .wheels
        .into_values()
        .chain(cfg.packs.into_values())
        .collect())
}
// Confirm an explicitly selected stricter runtime before any worker starts.
pub(super) fn strict_route(home: &Home, profile: &str) -> Result<String, String> {
    let cfg = config(home)?;
    let engine = cfg
        .backend
        .client_with(&cfg.gateway, None, cfg.resources.clone());
    check_route(home.factory_isolation, &cfg, profile, || {
        cfg.backend.cli()?;
        engine.check()?;
        if cfg.require_rootless {
            super::docker::require_rootless(&cfg.gateway, cfg.daemon_id.as_deref().unwrap_or(""))?;
        }
        super::docker::Docker {
            backend: cfg.backend,
            socket: &cfg.gateway,
            id: None,
            resources: cfg.resources.clone(),
        }
        .image_id(&cfg.image)
    })
}

fn check_route(
    isolation: super::Isolation,
    cfg: &Config,
    profile: &str,
    probe: impl FnOnce() -> Result<String, String>,
) -> Result<String, String> {
    let required = match isolation {
        super::Isolation::Gvisor => Backend::Gvisor,
        super::Isolation::Microvm => Backend::Kata,
        _ => return Err("isolation_backend_mismatch".into()),
    };
    if cfg.backend != required {
        return Err("isolation_backend_mismatch".into());
    }
    if cfg.fingerprint()? != profile {
        return Err("runtime_changed".into());
    }
    cfg.resources.validate()?;
    let image = probe()?;
    if image.is_empty() {
        return Err("invalid_image_identity".into());
    }
    Ok(image)
}

/// Configured engine and per-sandbox resources. Never includes gateway or credentials.
pub(super) fn engine_summary(home: &Home) -> Result<Value, String> {
    let cfg = config(home)?;
    Ok(
        json!({"backend":cfg.backend,"runtime_sha256":cfg.fingerprint()?,
        "cli_present":cfg.backend.cli().is_ok(),"cpus":cfg.resources.cpus,
        "memory_mib":cfg.resources.memory_mib,"workspace_mib":cfg.resources.workspace_mib}),
    )
}

pub(super) fn profile(home: &Home) -> Result<(Backend, String), String> {
    let cfg = config(home)?;
    Ok((cfg.backend, cfg.fingerprint()?))
}

// Provision using exactly the configuration checked here, even if an
// operator changes runtime.json while a job waits in the queue.
pub(super) fn create_for_job(
    home: &Home,
    dir: &Path,
    name: &str,
    profile: &str,
) -> Result<Value, String> {
    let cfg = config(home)?;
    if cfg.fingerprint()? != profile {
        return Err("runtime_changed".into());
    }
    create(dir, &state_path(dir, name)?, name, &cfg, None)
}

fn create(
    dir: &Path,
    path: &Path,
    name: &str,
    cfg: &Config,
    session: Option<session::Lease>,
) -> Result<Value, String> {
    if path.exists() {
        return Err("sandbox_already_registered".into());
    }
    fs::create_dir_all(dir).map_err(error)?;
    if fs::read_dir(dir)
        .map_err(error)?
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|ext| ext == "box"))
        .count()
        >= 2
    {
        return Err("sandbox_limit_reached".into());
    }
    let gateway = cfg
        .backend
        .client_with(&cfg.gateway, None, cfg.resources.clone());
    gateway.check()?;
    if cfg.require_rootless {
        super::docker::require_rootless(&cfg.gateway, cfg.daemon_id.as_deref().unwrap_or(""))?;
    }
    let mut env = Environment {
        backend: cfg.backend,
        // OpenShell accepts at most 19 characters including the prefix.
        sandbox: caller::new_id("os"),
        id: None,
        config: cfg.fingerprint()?,
        gateway: cfg.gateway.clone(),
        project: None,
        source_sha256: None,
        phase: Phase::Provisioning,
        session,
        resources: cfg.resources.clone(),
    };
    // Keep the generated name through an interrupted create so a failed
    // provision can be reconciled without accepting a caller's gateway ID.
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(error)?;
    serde_json::to_writer(&mut file, &env).map_err(error)?;
    file.persist_noclobber(path).map_err(error)?;
    let ttl = env
        .session
        .as_ref()
        .map(session::Lease::seconds)
        .transpose()?
        .unwrap_or(3600);
    let attempt = gateway
        .create(&env.sandbox, &cfg.image, ttl)
        .and_then(|info| {
            env.id = info["id"].as_str().map(str::to_owned);
            env.check(&info)
        });
    env.phase = if attempt.is_ok() {
        Phase::Empty
    } else {
        Phase::Failed
    };
    env.save(path)?;
    let mut result = env.summary(name);
    result["status"] = json!(attempt.err().unwrap_or_else(|| "created".into()));
    Ok(result)
}

fn remove(dir: &Path, path: &Path, name: &str, mut env: Environment) -> Result<Value, String> {
    if matches!(
        super::load(dir, name),
        Ok(Installed {
            source: Source::Project(_),
            ..
        })
    ) {
        return Err("remove_the_installed_agent_first".into());
    }
    let gateway = env.backend.client(&env.gateway, env.id.as_deref());
    gateway.check()?;
    if let Some(info) = gateway.get(&env.sandbox)? {
        if env.id.as_deref().is_some_and(|id| info["id"] != id) {
            return Err("sandbox_identity_changed".into());
        }
        if info["phase"] == "Deleting" {
            return Ok(json!({"status":"removing","next":"sandbox.remove"}));
        }
        env.phase = Phase::Removing;
        env.save(path)?;
        let removed = gateway.remove(&env.sandbox);
        drop(gateway);
        if !removed.inspect_err(|_| {
            env.phase = Phase::Failed;
            let _ = env.save(path);
        })? {
            return Ok(json!({"status":"removing","next":"sandbox.remove"}));
        }
    }
    fs::remove_file(path).map_err(error)?;
    Ok(json!({"name":name,"status":"removed"}))
}

// Device registrations only. No sandbox IDs, image names or source details.
pub(super) fn resources(dir: &Path, name: &str) -> Option<Value> {
    let env = read(&state_path(dir, name).ok()?).ok()?;
    if env.phase != Phase::Empty && env.project.is_none()
        || env.session.is_some()
        || env.backend.is_openshell()
    {
        return None;
    }
    super::docker::Docker {
        backend: env.backend,
        socket: &env.gateway,
        id: env.id.as_deref(),
        resources: env.resources.clone(),
    }
    .resources(&env.sandbox)
}

pub(super) fn inventory(dir: &Path, owner: &str, rows: &mut Vec<Value>) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(error)? {
        let path = entry.map_err(error)?.path();
        if path.extension().is_none_or(|s| s != "box") {
            continue;
        }
        let name = name_of(path.file_stem().and_then(|s| s.to_str()))?;
        let env = read(&state_path(dir, name)?)?;
        let label = if super::jobs::reserved(name) {
            "Temporary job"
        } else {
            name
        };
        rows.push(json!({"name":label,"caller":owner,"backend":env.backend,"phase":env.phase}));
    }
    Ok(())
}

pub(super) fn execute(
    home: &Home,
    bundle: &Bundle,
    dir: &Path,
    action: &str,
    target: Option<&str>,
    text: &str,
) -> Result<Value, String> {
    if action == "sandbox.status" && target.is_none() {
        let mut projects = Vec::new();
        if dir.exists() {
            for entry in fs::read_dir(dir).map_err(error)? {
                let path = entry.map_err(error)?.path();
                if path.extension().is_some_and(|ext| ext == "box") {
                    let name = name_of(path.file_stem().and_then(|s| s.to_str()))?;
                    let env = read(&state_path(dir, name)?)?;
                    projects.push(json!({"name":name,"phase":env.phase}));
                }
            }
        }
        let config = config(home);
        let capacity = crate::capacity::current(home);
        let status = match &config {
            Err(reason) => reason.clone(),
            Ok(cfg) => cfg
                .backend
                .cli()
                .and_then(|_| cfg.backend.client(&cfg.gateway, None).check())
                .and_then(|_| match cfg.backend {
                    Backend::Openshell => Ok(()),
                    Backend::Docker | Backend::Kata | Backend::Gvisor => super::docker::Docker {
                        backend: cfg.backend,
                        socket: &cfg.gateway,
                        id: None,
                        resources: cfg.resources.clone(),
                    }
                    .image_id(&cfg.image)
                    .map(|_| ()),
                })
                .err()
                .unwrap_or_else(|| "connected".into()),
        };
        return Ok(
            json!({"backend":config.as_ref().ok().map(|cfg|cfg.backend),"status":status,"build":BUILDERS,"inline_python":capacity.allows("sandbox.run").is_ok() && bundle.policy.allows("sandbox.run") && config.as_ref().is_ok_and(|c|c.inline_python),
             "sessions":config.as_ref().is_ok_and(|c|c.sessions && !c.backend.is_openshell()),
             "inline_languages":if capacity.allows("sandbox.run").is_ok() && bundle.policy.allows("sandbox.run"){config.as_ref().ok().map(|c|&c.inline_languages)}else{None},
             "generate_python":capacity.allows("factory.solve").is_ok() && bundle.policy.allows("factory.solve") && config.as_ref().is_ok_and(|c|c.generate_python),"model_mode":crate::provider::active_mode(home,bundle),
             "jobs_eligible":capacity.active("factory-jobs"),"repositories_configured":config.as_ref().is_ok_and(|c|!c.repositories.is_empty()),"parallel_jobs":capacity.parallel_jobs,"queue_capacity":capacity.queue_capacity,"projects":projects,"next":"factory.plan","native_fallback":false}),
        );
    }
    let name = name_of(target)?;
    let path = state_path(dir, name)?;
    if action == "sandbox.remove" {
        return remove(dir, &path, name, read(&path)?);
    }
    let cfg = config(home)?;
    if action == "sandbox.create" {
        if !text.is_empty() {
            return Err("sandbox.create accepts a name only".into());
        }
        if dir.join(format!("{name}.json")).exists() {
            return Err("name_already_installed".into());
        }
        return create(dir, &path, name, &cfg, None);
    }
    let mut env = read(&path)?;
    if action == "sandbox.status" {
        let mut result = env.summary(name);
        result["status"] = json!(env.verify(&cfg).err().unwrap_or_else(|| "ready".into()));
        if matches!(
            super::load(dir, name),
            Ok(Installed {
                source: Source::Project(_),
                ..
            })
        ) {
            result["next"] = json!("factory.run");
        }
        return Ok(result);
    }
    env.verify(&cfg)?;
    let gw = env
        .backend
        .client_with(&env.gateway, env.id.as_deref(), env.resources.clone());
    let outcome = match action {
        "factory.build" if env.phase == Phase::Empty => {
            let project: Project =
                serde_json::from_str(text).map_err(|_| "invalid_project_source")?;
            let local = project.validate(home, &cfg, bundle)?;
            let temp = tempfile::tempdir().map_err(error)?;
            let archive = temp.path().join("source.tar.gz");
            let workspace = workspace::Workspace::open(home, dir, name, &project)?;
            env.source_sha256 = Some(project.stage(local, &archive)?);
            env.project = Some(project.clone());
            env.phase = Phase::Building;
            env.save(&path)?;
            workspace
                .prepare(&archive, &[], &Default::default(), &[])
                .and_then(|_| workspace.survey("build", project.build_name()))
                .and_then(|_| gw.exec(&env.sandbox, &project.cwd(), project.command(action), None))
        }
        "factory.test" if env.phase == Phase::Built => {
            let project = env.project.as_ref().ok_or("project_missing")?;
            env.phase = Phase::Testing;
            env.save(&path)?;
            let output = gw.exec(&env.sandbox, &project.cwd(), project.command(action), None);
            if !matches!(project.build, Builder::Node | Builder::Python) {
                output.and_then(|msg| {
                    gw.exec(
                        &env.sandbox,
                        &project.cwd(),
                        &["test", "-f", project.output()],
                        None,
                    )
                    .and_then(|_| {
                        gw.exec(
                            &env.sandbox,
                            &project.cwd(),
                            &["test", "-x", project.output()],
                            None,
                        )
                    })
                    .map(|_| msg)
                })
            } else {
                output
            }
        }
        "factory.build" => return Err("fresh_sandbox_required".into()),
        "factory.test" => return Err("successful_build_required".into()),
        _ => return Err("unknown sandbox operation".into()),
    };
    env.phase = match (&outcome, action) {
        (Ok(_), "factory.build") => Phase::Built,
        (Ok(_), _) => Phase::Passed,
        _ => Phase::Failed,
    };
    env.save(&path)?;
    let mut result = env.summary(name);
    result["status"] = result["phase"].clone();
    match outcome {
        Ok(output) => result["output"] = json!(output),
        Err(err) => result["error"] = json!(err),
    }
    Ok(result)
}

pub(super) fn queue_wait(home: &Home) -> Option<Duration> {
    config(home)
        .ok()
        .and_then(|cfg| cfg.queue_wait_s)
        .map(Duration::from_secs)
}

pub(super) fn generation_enabled(home: &Home, check_gateway: bool) -> Result<(), String> {
    let cfg = config(home)?;
    if !cfg.generate_python || !cfg.inline_python {
        return Err("generation_disabled".into());
    }
    if check_gateway {
        cfg.backend.client(&cfg.gateway, None).check()?;
    }
    Ok(())
}

pub(super) fn validate_job(
    home: &Home,
    bundle: &Bundle,
    source: Option<&Project>,
) -> Result<(), String> {
    let cfg = config(home)?;
    if let Some(project) = source {
        project.validate(home, &cfg, bundle)?;
    } else if !cfg.inline_python {
        return Err("inline_python_disabled".into());
    }
    cfg.backend.cli()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_routes_are_scoped_and_never_substitute_an_engine() {
        use crate::factory::Isolation;
        let root = tempfile::tempdir().unwrap();
        let home = Home::new(root.path());
        let dir = root.path().join("factory");
        let routes = dir.join("runtimes");
        fs::create_dir_all(&routes).unwrap();
        let docker = r#"{"backend":"docker","image":"builder","inline_python":true}"#;
        fs::write(dir.join("runtime.json"), docker).unwrap();
        let gvisor = Isolation::Gvisor.scope(&home);
        assert!(matches!(config(&gvisor),Err(r) if r=="isolation_unavailable"));
        fs::write(routes.join("gvisor.json"), docker).unwrap();
        assert!(matches!(config(&gvisor),Err(r) if r=="isolation_backend_mismatch"));
        fs::write(
            routes.join("gvisor.json"),
            docker.replace("docker", "gvisor"),
        )
        .unwrap();
        assert!(backend(&gvisor).unwrap() == Backend::Gvisor);
        let vm = Isolation::Microvm.scope(&home);
        let gateway = Isolation::Gateway.scope(&home);
        assert!(matches!(config(&vm),Err(r) if r=="isolation_unavailable"));
        fs::write(routes.join("kata.json"), docker).unwrap();
        assert!(matches!(config(&vm),Err(r) if r=="isolation_backend_mismatch"));
        fs::write(
            routes.join("kata.json"),
            r#"{"backend":"kata","image":"vm","repositories":["local:reviewed"]}"#,
        )
        .unwrap();
        fs::write(
            routes.join("openshell.json"),
            r#"{"backend":"openshell","gateway":"allowed","image":"gateway","inline_python":true}"#,
        )
        .unwrap();
        assert!(backend(&vm).unwrap() == Backend::Kata);
        assert!(!config(&vm).unwrap().inline_python);
        assert!(backend(&gateway).unwrap() == Backend::Openshell);
        assert!(backend(&home).unwrap() == Backend::Docker);
        assert_ne!(profile(&vm).unwrap().1, profile(&home).unwrap().1);
        fs::remove_file(routes.join("kata.json")).unwrap();
        assert!(profile(&vm).is_err());
        assert!(backend(&home).unwrap() == Backend::Docker);
    }

    #[test]
    fn runtime_selection_fails_closed_and_binds_queued_jobs() {
        let root = tempfile::tempdir().unwrap();
        let home = Home::new(root.path());
        let dir = root.path().join("factory");
        fs::create_dir(&dir).unwrap();
        fs::write(
            dir.join("openshell.json"),
            r#"{"gateway":"local","image":"builder","inline_python":true}"#,
        )
        .unwrap();
        let (backend, old) = profile(&home).unwrap();
        assert!(backend == Backend::Openshell);
        let runtime = dir.join("runtime.json");
        fs::write(
            &runtime,
            r#"{"backend":"docker","image":"builder","inline_python":true}"#,
        )
        .unwrap();
        let cfg = config(&home).unwrap();
        assert!(cfg.backend == Backend::Docker);
        assert_eq!(cfg.gateway, "/var/run/docker.sock");
        assert_eq!(
            create_for_job(&home, &dir, "demo", &old).unwrap_err(),
            "runtime_changed"
        );
        for invalid in [
            r#"{"backend":"docker","gateway":"tcp://remote","image":"x","inline_python":true}"#,
            r#"{"backend":"other","gateway":"local","image":"x","inline_python":true}"#,
            r#"{"backend":"docker","image":"x","generate_python":true}"#,
        ] {
            fs::write(&runtime, invalid).unwrap();
            assert!(matches!(config(&home),Err(e) if e=="invalid_runtime_config"));
        }
    }

    #[test]
    fn uos_h06_require_rootless_needs_explicit_socket_and_keeps_default_fingerprint() {
        let root = tempfile::tempdir().unwrap();
        let home = Home::new(root.path());
        let dir = root.path().join("factory");
        fs::create_dir(&dir).unwrap();
        let runtime = dir.join("runtime.json");
        fs::write(
            &runtime,
            r#"{"backend":"docker","image":"builder","inline_python":true}"#,
        )
        .unwrap();
        let plain = config(&home).unwrap();
        assert!(!plain.require_rootless);
        let plain_fp = plain.fingerprint().unwrap();
        fs::write(
            &runtime,
            r#"{"backend":"docker","image":"builder","inline_python":true,"require_rootless":false}"#,
        )
        .unwrap();
        assert_eq!(config(&home).unwrap().fingerprint().unwrap(), plain_fp);
        fs::write(
            &runtime,
            r#"{"backend":"docker","image":"builder","inline_python":true,"require_rootless":true}"#,
        )
        .unwrap();
        assert!(
            matches!(config(&home), Err(e) if e == "invalid_runtime_config" || e == "rootless_socket_required")
        );
        fs::write(
            &runtime,
            r#"{"backend":"docker","gateway":"/var/run/docker.sock","image":"builder","inline_python":true,"require_rootless":true}"#,
        )
        .unwrap();
        assert!(matches!(config(&home), Err(e) if e == "rootless_socket_required"));
        fs::write(
            &runtime,
            r#"{"backend":"docker","gateway":"/run/user/1000/docker.sock","image":"builder","inline_python":true,"require_rootless":true}"#,
        )
        .unwrap();
        assert!(matches!(config(&home), Err(e) if e == "daemon_identity_required"));
        fs::write(
            &runtime,
            r#"{"backend":"docker","gateway":"/run/user/1000/docker.sock","image":"builder","inline_python":true,"require_rootless":true,"daemon_id":"daemon-aaa"}"#,
        )
        .unwrap();
        let cfg = config(&home).unwrap();
        assert!(cfg.require_rootless);
        assert_eq!(cfg.gateway, "/run/user/1000/docker.sock");
        assert_eq!(cfg.daemon_id.as_deref(), Some("daemon-aaa"));
    }

    #[test]
    fn draft_pin_rejects_a_replaced_archive() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("original");
        fs::write(&file, b"one").unwrap();
        let project:Project=serde_json::from_value(json!({"repo":"local:example","revision":"a".repeat(40),"build":"go","backend":"docker","archive_sha256":digest(&file).unwrap()})).unwrap();
        let dest = temp.path().join("stage");
        assert!(project.stage(Some(file.clone()), &dest).is_ok());
        fs::write(&file, b"two").unwrap();
        assert_eq!(
            project.stage(Some(file), &dest).unwrap_err(),
            "source_changed"
        );
    }

    #[test]
    fn only_explicit_sources_and_safe_subdirectories() {
        let mut cfg = Config {
            backend: Backend::Openshell,
            gateway: "local".into(),
            image: "reviewed-image".into(),
            repositories: vec!["local:example".into()],
            inline_python: false,
            inline_languages: vec![],
            sessions: false,
            generate_python: false,
            wheels: Default::default(),
            packs: Default::default(),
            require_rootless: false,
            daemon_id: None,
            queue_wait_s: None,
            resources: crate::factory::docker::Resources::default(),
        };
        assert!(cfg.approves("local:example"));
        assert!(!cfg.approves("https://github.com/owner/project"));
        cfg.repositories = vec!["https://github.com/*".into()];
        assert!(cfg.approves("https://github.com/owner/project"));
        for repo in [
            "local:example",
            "https://github.com/team/../project",
            "https://github.com/team/..",
            "https://github.com/team/repo.git",
            "https://github.com/team/repo?x",
            "https://github.com/team/repo#main",
            "https://github.com/team/repo/dir",
            "https://github.com.evil.invalid/team/repo",
            "http://github.com/a/b",
        ] {
            assert!(!cfg.approves(repo), "{repo}");
        }
        for part in ["..", ".", "", "--path", "dir;cmd", "a/b", "a b", "a\\b"] {
            assert!(!valid_part(part), "{part}");
        }
    }

    #[test]
    fn managed_sources_require_typed_build_and_backend() {
        let mut spec = json!({"repo":"local:logs","revision":"a".repeat(40),"build":"python","backend":"openshell"});
        let p = serde_json::from_value::<Project>(spec.clone()).unwrap();
        assert_eq!(
            p.command("factory.run"),
            ["python3", "-E", "-s", "worker.py"]
        );
        spec["backend"] = json!("native");
        assert!(serde_json::from_value::<Source>(spec.clone()).is_err());
        spec["backend"] = json!("openshell");
        spec["build"] = json!("make");
        let p = serde_json::from_value::<Project>(spec.clone()).unwrap();
        assert_eq!(p.command("factory.test"), ["make", "test"]);
        spec["command"] = json!("external");
        assert!(serde_json::from_value::<Source>(spec).is_err());
    }

    #[test]
    fn reject_replaced_sandbox_or_changed_policy() {
        let env = Environment {
            backend: Backend::Openshell,
            sandbox: caller::new_id("os"),
            id: Some("only-this".into()),
            gateway: "local".into(),
            config: String::new(),
            project: None,
            source_sha256: None,
            phase: Phase::Empty,
            session: None,
            resources: crate::factory::docker::Resources::default(),
        };
        assert!(env.sandbox.len() <= 19);
        let info = json!({"id":"only-this","phase":"Ready","policy":{"version":1,
            "landlock":{"compatibility":"hard_requirement"},
            "filesystem_policy":{"include_workdir":true,"read_write":["/tmp","/dev/null"],
            "read_only":["/bin","/usr","/lib","/proc","/dev/urandom","/etc"]}}});
        assert!(env.check(&info).is_ok());
        for (pointer, value) in [
            ("/id", json!("changed")),
            ("/phase", json!("Stopped")),
            ("/policy/landlock/compatibility", json!("best_effort")),
            ("/policy/filesystem_policy/read_write", json!(["/"])),
        ] {
            let mut changed = info.clone();
            *changed.pointer_mut(pointer).unwrap() = value;
            assert!(env.check(&changed).is_err());
        }
        let mut network = info;
        network["policy"]["network_policies"] = json!({"new-rule":{}});
        assert!(env.check(&network).is_err());
    }

    #[test]
    fn uos_v05_default_runtime_keeps_serialization_and_fingerprint() {
        let root = tempfile::tempdir().unwrap();
        let home = Home::new(root.path());
        let dir = root.path().join("factory");
        fs::create_dir(&dir).unwrap();
        let runtime = dir.join("runtime.json");
        fs::write(
            &runtime,
            r#"{"backend":"docker","image":"builder","inline_python":true}"#,
        )
        .unwrap();
        let plain = config(&home).unwrap();
        assert!(plain.resources.is_default());
        let encoded = serde_json::to_value(&plain).unwrap();
        assert!(encoded.get("resources").is_none());
        let plain_fp = plain.fingerprint().unwrap();
        fs::write(
            &runtime,
            r#"{"backend":"docker","image":"builder","inline_python":true,"resources":{"cpus":1,"memory_mib":512,"workspace_mib":128}}"#,
        )
        .unwrap();
        assert_eq!(config(&home).unwrap().fingerprint().unwrap(), plain_fp);
    }

    #[test]
    fn uos_v05_approved_profile_changes_identity_and_rejects_raw_flags() {
        let root = tempfile::tempdir().unwrap();
        let home = Home::new(root.path());
        let dir = root.path().join("factory");
        fs::create_dir(&dir).unwrap();
        let runtime = dir.join("runtime.json");
        fs::write(
            &runtime,
            r#"{"backend":"docker","image":"builder","inline_python":true}"#,
        )
        .unwrap();
        let plain_fp = config(&home).unwrap().fingerprint().unwrap();
        fs::write(
            &runtime,
            r#"{"backend":"docker","image":"builder","inline_python":true,"resources":{"cpus":2,"memory_mib":1024,"workspace_mib":256}}"#,
        )
        .unwrap();
        let larger = config(&home).unwrap();
        assert_eq!(larger.resources.cpus, 2);
        assert_ne!(larger.fingerprint().unwrap(), plain_fp);
        fs::write(
            &runtime,
            r#"{"backend":"docker","image":"builder","inline_python":true,"resources":{"cpus":1,"memory_mib":256,"workspace_mib":64}}"#,
        )
        .unwrap();
        assert_eq!(config(&home).unwrap().resources.memory_mib, 256);
        for invalid in [
            r#"{"backend":"docker","image":"builder","inline_python":true,"resources":{"cpus":2,"flags":["--privileged"]}}"#,
            r#"{"backend":"docker","image":"builder","inline_python":true,"resources":"--cpus=8"}"#,
            r#"{"backend":"openshell","gateway":"local","image":"builder","inline_python":true,"resources":{"cpus":2,"memory_mib":1024,"workspace_mib":256}}"#,
            r#"{"backend":"docker","image":"builder","inline_python":true,"resources":{"cpus":8,"memory_mib":1024,"workspace_mib":256}}"#,
        ] {
            fs::write(&runtime, invalid).unwrap();
            assert!(config(&home).is_err(), "{invalid}");
        }
    }

    struct FakeEngine {
        files: std::cell::RefCell<Vec<String>>,
        calls: std::cell::RefCell<Vec<(Vec<String>, Option<String>)>>,
        stdout: String,
    }

    impl Engine for FakeEngine {
        fn check(&self) -> Result<(), String> {
            Ok(())
        }
        fn create(&self, _name: &str, _image: &str, _ttl: u64) -> Result<Value, String> {
            Err("unused".into())
        }
        fn get(&self, _name: &str) -> Result<Option<Value>, String> {
            Ok(None)
        }
        fn remove(&self, _name: &str) -> Result<bool, String> {
            Ok(true)
        }
        fn upload(&self, _name: &str, source: &Path, destination: &str) -> Result<(), String> {
            self.files
                .borrow_mut()
                .push(format!("{}:{}", destination, source.display()));
            Ok(())
        }
        fn exec(
            &self,
            _name: &str,
            _cwd: &str,
            argv: &[&str],
            task: Option<&str>,
        ) -> Result<String, String> {
            self.calls.borrow_mut().push((
                argv.iter().map(|part| (*part).to_string()).collect(),
                task.map(str::to_owned),
            ));
            if argv.contains(&"src/missing.py") {
                return Err("missing".into());
            }
            if argv.first() == Some(&"python3") && argv.get(3) == Some(&"src/total.py") {
                return Ok(self.stdout.clone());
            }
            Ok(String::new())
        }
    }

    #[test]
    fn uos_a08_strict_route_requires_matching_registered_runtime() {
        use crate::factory::{docker::check_registration, Isolation};
        for (isolation, name, backend, evidence) in [
            (
                Isolation::Gvisor,
                "gvisor",
                Backend::Gvisor,
                r#"{"path":"/usr/bin/runsc"}"#,
            ),
            (
                Isolation::Microvm,
                "kata",
                Backend::Kata,
                r#"{"runtimeType":"io.containerd.kata.v2"}"#,
            ),
        ] {
            let cfg: Config = serde_json::from_value(json!({
                "backend": name, "gateway": "/run/fixture.sock", "image": "builder",
                "repositories": ["local:app"]
            }))
            .unwrap();
            let profile = cfg.fingerprint().unwrap();
            let route = |isolation, profile: &str, raw: &str| {
                check_route(isolation, &cfg, profile, || {
                    check_registration(backend, raw)?;
                    Ok(format!("sha256:{}", "a".repeat(64)))
                })
            };
            assert!(route(isolation, &profile, evidence).is_ok());
            assert!(route(isolation, &profile, "null").is_err());
            assert!(route(isolation, &profile, r#"{"path":"/usr/bin/runc"}"#).is_err());
            assert!(route(isolation, "stale", evidence).is_err());
            assert!(route(Isolation::Container, &profile, evidence).is_err());
            let other = if isolation == Isolation::Gvisor {
                Isolation::Microvm
            } else {
                Isolation::Gvisor
            };
            assert!(route(other, &profile, evidence).is_err());
            let mut weak = serde_json::to_value(&cfg).unwrap();
            weak["resources"] = json!({"cpus": 0});
            let weak: Config = serde_json::from_value(weak).unwrap();
            let weak_profile = weak.fingerprint().unwrap();
            assert!(check_route(isolation, &weak, &weak_profile, || panic!("probed")).is_err());
        }
    }

    #[test]
    fn uos_v06_approved_cli_runs_without_worker_and_hides_answers() {
        assert_eq!(
            verifier_argv("src/total.py", Backend::Docker).unwrap(),
            ["python3", "-E", "-s", "src/total.py"]
        );
        let engine = FakeEngine {
            files: Default::default(),
            calls: Default::default(),
            stdout: "42\n".into(),
        };
        let output = run_verifier_cli(
            &engine,
            "box",
            "/workspace",
            Backend::Docker,
            "src/total.py",
            "2 3",
        )
        .unwrap();
        assert_eq!(output.trim_end_matches(['\r', '\n']), "42");
        for (argv, stdin) in engine.calls.borrow().iter() {
            assert!(!argv.iter().any(|part| part.contains("42")));
            assert_ne!(stdin.as_deref(), Some("42"));
            assert!(!argv.iter().any(|part| part == "worker.py"));
        }
        assert!(engine.files.borrow().is_empty());
    }

    #[test]
    fn uos_v06_rejects_unsafe_entry_missing_file_and_surprise_backend() {
        for entry in [
            "-c",
            "python3 -c pass",
            "../total.py",
            "src/total.py;id",
            "/tmp/total.py",
        ] {
            assert!(verifier_argv(entry, Backend::Docker).is_err(), "{entry}");
        }
        assert!(verifier_argv("src/total.py", Backend::Openshell).is_err());
        let engine = FakeEngine {
            files: Default::default(),
            calls: Default::default(),
            stdout: "42\n".into(),
        };
        assert!(run_verifier_cli(
            &engine,
            "box",
            "/workspace",
            Backend::Docker,
            "src/missing.py",
            "2 3",
        )
        .is_err());
        assert!(engine
            .calls
            .borrow()
            .iter()
            .all(|(argv, _)| argv.get(3) != Some(&"src/total.py".to_string())));
    }

    fn wheel_home(bytes: &[u8], pin: &str) -> (tempfile::TempDir, Home, String) {
        let root = tempfile::tempdir().unwrap();
        let home = Home::new(root.path());
        let dir = root.path().join("factory");
        fs::create_dir_all(dir.join("wheels")).unwrap();
        let hash = hex::encode(Sha256::digest(bytes));
        fs::write(dir.join(format!("wheels/{hash}.whl")), bytes).unwrap();
        fs::write(
            dir.join("runtime.json"),
            format!(
                r#"{{"backend":"docker","image":"builder","inline_python":true,"wheels":{{"{pin}":"{hash}"}}}}"#
            ),
        )
        .unwrap();
        let digest = dependency_digest(&config(&home).unwrap().wheels);
        (root, home, digest)
    }

    #[test]
    fn uos_v07_approved_wheel_and_zero_dependencies_bind_the_same_digest() {
        let (_root, home, digest) = wheel_home(b"approved-wheel", "demo==1.0");
        assert_eq!(
            approve_dependencies(&home, &["demo==1.0".into()], &digest).unwrap(),
            digest
        );
        let empty = tempfile::tempdir().unwrap();
        let empty_home = Home::new(empty.path());
        fs::create_dir(empty.path().join("factory")).unwrap();
        fs::write(
            empty.path().join("factory/runtime.json"),
            r#"{"backend":"docker","image":"builder","inline_python":true}"#,
        )
        .unwrap();
        let empty_digest = dependency_digest(&config(&empty_home).unwrap().wheels);
        assert_eq!(
            approve_dependencies(&empty_home, &[], &empty_digest).unwrap(),
            empty_digest
        );
        assert_eq!(
            approve_dependencies(&home, &["demo==1.0".into()], &digest).unwrap(),
            approve_dependencies(&home, &["demo==1.0".into()], &digest).unwrap()
        );
    }

    #[test]
    fn uos_v07_refuses_mismatch_missing_unexpected_remote_and_source_builds() {
        let (root, home, digest) = wheel_home(b"approved-wheel", "demo==1.0");
        let before = fs::read_dir(root.path().join("factory/wheels"))
            .unwrap()
            .count();
        for required in [
            vec!["other==1.0".into()],
            vec!["https://example.invalid/demo.whl".into()],
            vec!["demo==1.0".into(), "extra==2.0".into()],
            vec!["git+https://example.invalid/demo.git".into()],
        ] {
            let err = approve_dependencies(&home, &required, &digest).unwrap_err();
            assert_eq!(err, "verification_unavailable");
            assert!(!err.contains("approved-wheel"));
        }
        fs::write(
            root.path().join("factory/wheels").join(format!(
                "{}.whl",
                hex::encode(Sha256::digest(b"approved-wheel"))
            )),
            b"changed-wheel",
        )
        .unwrap();
        assert!(approve_dependencies(&home, &["demo==1.0".into()], &digest).is_err());
        fs::remove_file(root.path().join("factory/wheels").join(format!(
            "{}.whl",
            hex::encode(Sha256::digest(b"approved-wheel"))
        )))
        .unwrap();
        assert!(approve_dependencies(&home, &["demo==1.0".into()], &digest).is_err());
        assert_eq!(
            fs::read_dir(root.path().join("factory/wheels"))
                .unwrap()
                .count(),
            before - 1
        );
        assert!(!root.path().join("factory/jobs").exists());
    }

    struct SuiteEngine {
        stdout: Result<String, String>,
        calls: std::cell::RefCell<Vec<(Vec<String>, Option<String>)>>,
    }

    impl Engine for SuiteEngine {
        fn check(&self) -> Result<(), String> {
            Ok(())
        }
        fn create(&self, _name: &str, _image: &str, _ttl: u64) -> Result<Value, String> {
            Err("unused".into())
        }
        fn get(&self, _name: &str) -> Result<Option<Value>, String> {
            Ok(None)
        }
        fn remove(&self, _name: &str) -> Result<bool, String> {
            Ok(true)
        }
        fn upload(&self, _name: &str, _source: &Path, _destination: &str) -> Result<(), String> {
            Ok(())
        }
        fn exec(
            &self,
            _name: &str,
            _cwd: &str,
            argv: &[&str],
            task: Option<&str>,
        ) -> Result<String, String> {
            self.calls.borrow_mut().push((
                argv.iter().map(|part| (*part).to_string()).collect(),
                task.map(str::to_owned),
            ));
            self.stdout.clone()
        }
    }

    #[test]
    fn uos_v08_complete_suite_failure_and_skip_are_parsed() {
        let complete = r#"{"completed":2,"discovered":2,"status":0,"stopped":false,"suite":"unittest","tests":[{"id":"mod.Case.test_a","result":"pass"},{"id":"mod.Case.test_b","result":"pass"}]}"#;
        let report = parse_suite_report(complete, 0).unwrap();
        assert_eq!(report.completed, 2);
        let failed = "noise\n{\"completed\":1,\"discovered\":1,\"status\":1,\"stopped\":false,\"suite\":\"unittest\",\"tests\":[{\"id\":\"mod.Case.test_a\",\"result\":\"fail\"}]}";
        assert_eq!(
            parse_suite_report(failed, 1).unwrap().tests[0].result,
            "fail"
        );
        let skipped = r#"{"completed":1,"discovered":1,"status":0,"stopped":false,"suite":"unittest","tests":[{"id":"mod.Case.test_a","result":"skip"}]}"#;
        assert_eq!(
            parse_suite_report(skipped, 0).unwrap().tests[0].result,
            "skip"
        );
        let command = workspace::verification_suite_command();
        assert_eq!(&command[..4], ["python3", "-E", "-s", "-c"]);
        assert!(command[4].contains("test.id()"));
        assert!(!command[4].contains("input"));
        assert!(!command[4].contains("oracle"));
        let engine = SuiteEngine {
            stdout: Ok(complete.into()),
            calls: Default::default(),
        };
        assert_eq!(
            collect_suite_report(&engine, "box", "/workspace", 0)
                .unwrap()
                .completed,
            2
        );
        for (argv, stdin) in engine.calls.borrow().iter() {
            assert_eq!(stdin.as_deref(), None);
            assert!(!argv.iter().any(|part| part.contains("expect")));
            assert!(!argv.iter().any(|part| part == "worker.py"));
        }
    }

    #[test]
    fn uos_v08_rejects_duplicates_truncation_zero_discovery_and_success_text() {
        for (output, status) in [
            (
                r#"{"completed":2,"discovered":2,"status":0,"stopped":false,"suite":"unittest","tests":[{"id":"mod.Case.test_a","result":"pass"},{"id":"mod.Case.test_a","result":"pass"}]}"#,
                0,
            ),
            (
                r#"{"completed":1,"discovered":1,"status":0,"stopped":false,"suite":"unittest","tests":[{"id":"mod.Case.test_a""#,
                0,
            ),
            (
                r#"{"completed":0,"discovered":0,"status":0,"stopped":false,"suite":"unittest","tests":[]}"#,
                0,
            ),
            ("OK", 0),
            (
                r#"{"completed":1,"discovered":1,"status":0,"stopped":false,"suite":"unittest","tests":[{"id":"mod.Case.test_a","result":"pass"}]}"#,
                1,
            ),
            (
                r#"{"completed":1,"discovered":2,"status":2,"stopped":true,"suite":"unittest","tests":[{"id":"mod.Case.test_a","result":"pass"}]}"#,
                0,
            ),
        ] {
            assert_eq!(
                parse_suite_report(output, status).unwrap_err(),
                "invalid_verification"
            );
        }
        let engine = SuiteEngine {
            stdout: Ok("OK".into()),
            calls: Default::default(),
        };
        assert_eq!(
            collect_suite_report(&engine, "box", "/workspace", 0).unwrap_err(),
            "invalid_verification"
        );
        assert_eq!(engine.calls.borrow().len(), 1);
    }
}
