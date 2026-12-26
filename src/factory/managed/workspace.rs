//! Narrow execution interface for staged changes. All project bytes remain
//! data until the device has allocated and validated a sandbox.
use super::*;
use std::collections::BTreeMap;

pub(in crate::factory) type Sources = BTreeMap<String, Option<String>>;
pub(in crate::factory) type Changes = BTreeMap<String, String>;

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
        Ok(Self { home, env, project })
    }
    pub(in crate::factory) fn prepare(
        &self,
        archive: &Path,
        paths: &[String],
        changes: &Changes,
    ) -> Result<Sources, String> {
        let client = self.env.client();
        client.upload(&self.env.sandbox, archive, "/workspace/source.tar.gz")?;
        let input = json!({"paths":paths,"files":changes,"subdir":self.project.subdir}).to_string();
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

    pub(in crate::factory) fn check(&self, step: &str) -> Result<(), String> {
        self.env.verify(&config(self.home)?)?;
        let command: &[&str] = match step {
            "build" => self.project.command("factory.build"),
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
