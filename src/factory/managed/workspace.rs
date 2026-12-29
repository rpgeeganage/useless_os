//! Narrow execution interface for staged changes. All project bytes remain
//! data until the device has allocated and validated a sandbox.
use super::*;
use std::collections::BTreeMap;

// Only inside the prepared sandbox. Node's default discovery omits the
// repository worker contract. Run both so a mixed project cannot hide a
// failing worker test behind a passing conventional suite.
const NODE_SUITE: &str = r#"import os, pathlib, subprocess
cmd = ["node", "--test", "--test-reporter=tap"]
if pathlib.Path("test_worker.js").is_file():
    subprocess.run([*cmd, "test_worker.js"], check=True)
os.execvp("node", cmd)
"#;

pub(in crate::factory) type Sources = BTreeMap<String, Option<String>>;
pub(in crate::factory) type Changes = BTreeMap<String, Option<String>>;

#[derive(Deserialize)]
pub(in crate::factory) struct Snapshot {
    pub files: Sources,
    pub executable: Vec<String>,
}

impl Project {
    pub(in crate::factory) fn snapshot(
        &self,
        home: &Home,
        bundle: &Bundle,
        dest: &Path,
    ) -> Result<String, String> {
        self.stage(self.validate(home, &config(home)?, bundle)?, dest)
    }
}

pub(in crate::factory) struct Workspace<'a> {
    home: &'a Home,
    env: Environment,
    snapshots: Option<(&'a Path, &'a str, bool)>,
    project: &'a Project,
}

impl<'a> Workspace<'a> {
    pub(in crate::factory) fn open(
        home: &'a Home,
        dir: &Path,
        name: &str,
        project: &'a Project,
    ) -> Result<Self, String> {
        let env = read(&state_path(dir, name)?)?;
        if env.phase != Phase::Empty {
            return Err("fresh_sandbox_required".into());
        }
        env.verify(&config(home)?)?;
        Ok(Self {
            home,
            env,
            project,
            snapshots: None,
        })
    }
    pub(in crate::factory) fn release_inputs(
        mut self,
        dir: &'a Path,
        program: &'a str,
        replay: bool,
    ) -> Self {
        self.snapshots = Some((dir, program, replay));
        self
    }
    fn dependency(&self, relative: &str, hash: &str) -> Result<PathBuf, String> {
        let path = paths::confined_join(&self.home.root, Path::new(relative))?;
        if let Some((dir, program, replay)) = self.snapshots {
            use crate::factory::jobs::snapshots;
            let dir = &snapshots::root(dir, program)?;
            if !replay {
                if fs::metadata(&path).map_err(error)?.len() > 40 * 1024 * 1024 {
                    return Err("dependency_too_large".into());
                }
                snapshots::put(
                    dir,
                    hash,
                    &fs::read(path).map_err(error)?,
                    crate::factory::jobs::controller::snapshot_cap(self.home, program)?,
                )?;
            }
            return snapshots::blob(dir, hash);
        }
        Ok(path)
    }
    pub(in crate::factory) fn prepare(
        &self,
        archive: &Path,
        paths: &[String],
        changes: &Changes,
        executable: &[String],
    ) -> Result<Snapshot, String> {
        let client = self.env.client();
        client.upload(&self.env.sandbox, archive, "/workspace/source.tar.gz")?;
        let input = json!({"paths":paths,"files":changes,"executable":executable,"subdir":self.project.subdir}).to_string();
        let output = client
            .exec(
                &self.env.sandbox,
                ROOT,
                &["python3", "-I", "-S", "-c", include_str!("prepare.py")],
                Some(&input),
            )
            .map_err(|_| "workspace_preparation_failed")?;
        serde_json::from_str(&output).map_err(|_| "workspace_read_failed".into())
    }

    pub(in crate::factory) fn capture(&self) -> Result<Vec<u8>, String> {
        self.env.verify(&config(self.home)?)?;
        self.env
            .client()
            .capture(&self.project.cwd(), self.project.output())
    }
    pub(in crate::factory) fn restore(&self, verified: &Path) -> Result<(), String> {
        self.env.verify(&config(self.home)?)?;
        let client = self.env.client();
        client.upload(&self.env.sandbox, verified, "/tmp/approved-worker")?;
        let code="import pathlib,sys; p=pathlib.Path(sys.argv[1]); assert not any(d.is_symlink() for d in p.parents); p.parent.mkdir(parents=True,exist_ok=True); p.open('xb').write(pathlib.Path('/tmp/approved-worker').read_bytes()); p.chmod(0o700)";
        client
            .exec(
                &self.env.sandbox,
                &self.project.cwd(),
                &["python3", "-I", "-S", "-c", code, self.project.output()],
                None,
            )
            .map(|_| ())
    }
    pub(in crate::factory) fn inventory(&self, built: bool) -> Result<Value, String> {
        self.env.verify(&config(self.home)?)?;
        let arg = if built { self.project.output() } else { "" };
        let out = self
            .env
            .client()
            .exec(
                &self.env.sandbox,
                &self.project.cwd(),
                &[
                    "python3",
                    "-I",
                    "-S",
                    "-c",
                    include_str!("inventory.py"),
                    arg,
                ],
                Some(""),
            )
            .map_err(|_| "inventory_failed")?;
        let value: Value = serde_json::from_str(&out).map_err(|_| "invalid_inventory")?;
        if built
            && (value["name"] != arg
                || !value["sha256"]
                    .as_str()
                    .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())))
        {
            return Err("invalid_build_digest".into());
        }
        Ok(value)
    }

    pub(super) fn survey(&self, mode: &str, builder: Value) -> Result<Value, String> {
        self.survey_with_config(mode, builder, config(self.home)?)
    }

    pub(in crate::factory) fn verify_dependencies(&self, expected: &str) -> Result<(), String> {
        let cfg = config(self.home)?;
        if dependency_digest(&cfg.wheels) != expected {
            return Err("verification_unavailable".into());
        }
        self.survey_with_config("verify", json!("python"), cfg)
            .map(|_| ())
    }

    fn survey_with_config(&self, mode: &str, builder: Value, cfg: Config) -> Result<Value, String> {
        self.env.verify(&cfg)?;
        let client = self.env.client();
        let mut total = 0u64;
        if builder.is_null() || builder == "python" {
            for hash in cfg.wheels.values() {
                let path = self.dependency(&format!("factory/wheels/{hash}.whl"), hash)?;
                if !path.is_file() {
                    return Err("approved_wheel_missing".into());
                }
                total = total.saturating_add(fs::metadata(&path).map_err(error)?.len());
                if total > 16 * 1024 * 1024 || digest(&path)? != *hash {
                    return Err("invalid_approved_wheel".into());
                }
                client.upload(&self.env.sandbox, &path, &format!("/tmp/uos-{hash}.whl"))?;
            }
        }
        let mut packs = BTreeMap::new();
        if !cfg.packs.is_empty() && builder != "python" {
            // Only transfer the exact approved archive matching a manifest in this snapshot.
            let files = client
                .exec(
                    &self.env.sandbox,
                    &self.project.cwd(),
                    &["python3", "-I", "-c", include_str!("survey.py")],
                    Some(r#"{"mode":"manifests"}"#),
                )
                .map_err(|_| "manifest_check_failed")?;
            let keys: Vec<String> =
                serde_json::from_str(&files).map_err(|_| "manifest_check_failed")?;
            for key in keys {
                if let Some(hash) = cfg.packs.get(&key) {
                    let path = self.dependency(&format!("factory/packs/{hash}.tar.gz"), hash)?;
                    total = total.saturating_add(
                        fs::metadata(&path)
                            .map_err(|_| "approved_pack_missing")?
                            .len(),
                    );
                    if !path.is_file() || total > 40 * 1024 * 1024 || digest(&path)? != *hash {
                        return Err("invalid_dependency_pack".into());
                    }
                    client.upload(&self.env.sandbox, &path, &format!("/tmp/uos-{hash}.tar.gz"))?;
                    packs.insert(key, hash);
                }
            }
        }
        let input = json!({"mode":mode,"builder":builder,"cache":cfg.wheels,
            "packs":packs,"managed":cfg.packs.keys().filter_map(|k|k.split_once(':').map(|v|v.0)).collect::<Vec<_>>()}).to_string();
        let raw = client
            .exec(
                &self.env.sandbox,
                &self.project.cwd(),
                &["python3", "-I", "-c", include_str!("survey.py")],
                Some(&input),
            )
            .map_err(|_| "toolchain_or_dependency_check_failed")?;
        if matches!(mode, "build" | "verify") {
            Ok(Value::Null)
        } else {
            serde_json::from_str(&raw).map_err(|_| "invalid_preparation".into())
        }
    }

    pub(in crate::factory) fn coverage(&self) -> Result<u64, String> {
        self.env.verify(&config(self.home)?)?;
        let result = self
            .env
            .client()
            .exec(
                &self.env.sandbox,
                &self.project.cwd(),
                &["python3", "-E", "-s", "-c", include_str!("coverage.py")],
                Some(""),
            )
            .map_err(|_| "verification_failed")?;
        result
            .lines()
            .last()
            .and_then(|line| line.strip_prefix("uos-lines="))
            .and_then(|v| v.parse().ok())
            .filter(|v| *v <= 100)
            .ok_or_else(|| "coverage_unavailable".into())
    }

    // Exercise the project test target directly. Do not require a worker
    // binary, a worker.py module, an installation, or an invocation.
    pub(in crate::factory) fn test_only(&self) -> Result<String, String> {
        self.survey("build", self.project.build_name())?;
        self.env.verify(&config(self.home)?)?;
        let mut command = self.project.command("factory.test").to_vec();
        match self.project.build {
            Builder::Python => command = vec!["python3", "-E", "-s", "-c", UNITTEST],
            Builder::Node => command = vec!["python3", "-I", "-S", "-c", NODE_SUITE],
            Builder::Go => command.insert(command.len() - 1, "-v"),
            Builder::Rust | Builder::Make => {}
        }
        let output =
            self.env
                .client()
                .exec(&self.env.sandbox, &self.project.cwd(), &command, None)?;
        inline::tested(output, &self.project.build)
    }

    pub(in crate::factory) fn check(&self, step: &str) -> Result<(), String> {
        self.env.verify(&config(self.home)?)?;
        let command: &[&str] = match step {
            "build" => {
                self.survey("build", self.project.build_name())?;
                self.project.command("factory.build")
            }
            "test" => self.project.command("factory.test"),
            "ruff" => &["ruff", "check", "--isolated", "."],
            "mypy" => &["mypy", "--config-file=/dev/null", "."],
            "pytest" => &["python3", "-E", "-s", "-m", "pytest", "-q"],
            "bandit" => &["bandit", "-r", "."],
            "gitleaks" => &["gitleaks", "dir", "--redact", "."],
            _ => return Err("unsupported_check".into()),
        };
        self.env
            .client()
            .exec(&self.env.sandbox, &self.project.cwd(), command, None)
            .map(|_| ())
            .map_err(|_| "verification_failed".into())
    }

    pub(in crate::factory) fn evaluate(&self, input: &str) -> Result<String, String> {
        self.env.verify(&config(self.home)?)?;
        self.env
            .client()
            .exec(
                &self.env.sandbox,
                &self.project.cwd(),
                self.project.command("factory.run"),
                Some(input),
            )
            .map_err(|_| "worker_execution_failed".into())
    }
}

#[cfg(test)]
pub(super) fn verification_suite_command() -> [&'static str; 5] {
    ["python3", "-E", "-s", "-c", include_str!("verify_suite.py")]
}

#[cfg(test)]
impl Workspace<'_> {
    pub(super) fn run_verification_suite(&self) -> Result<(String, i32), String> {
        self.env.verify(&config(self.home)?)?;
        match self.env.client().exec(
            &self.env.sandbox,
            &self.project.cwd(),
            &verification_suite_command(),
            None,
        ) {
            Ok(output) => Ok((output, 0)),
            Err(output) => Ok((output, 1)),
        }
    }

    pub(super) fn run_verification_case(
        &self,
        backend: Backend,
        entry: &str,
        input: &str,
    ) -> Result<String, String> {
        self.env.verify(&config(self.home)?)?;
        run_verifier_cli(
            self.env.client().as_ref(),
            &self.env.sandbox,
            &self.project.cwd(),
            backend,
            entry,
            input,
        )
    }
}
