//! Fixed toolchain invocations inside a verified managed environment.
use super::*;
use crate::factory::jobs::Python;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(in crate::factory) enum Language {
    Node,
    Go,
    Rust,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::factory) struct Code {
    #[serde(default, skip_serializing_if = "crate::factory::Isolation::is_default")]
    isolation: crate::factory::Isolation,
    language: Language,
    code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    session: Option<session::Session>,
    #[serde(default)]
    input: String,
    tests: Option<String>,
    expect: Option<String>,
}

// Untagged keeps existing Python job fingerprints stable. Reject mixed forms.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub(in crate::factory) enum Inline {
    Python(Python),
    Code(Code),
}

impl Inline {
    pub(in crate::factory) fn isolation(&self) -> crate::factory::Isolation {
        match self {
            Self::Python(p) => p.isolation,
            Self::Code(p) => p.isolation,
        }
    }
    pub(in crate::factory) fn session(&self) -> Option<&session::Session> {
        match self {
            Self::Python(p) => p.session.as_ref(),
            Self::Code(p) => p.session.as_ref(),
        }
    }
    pub(in crate::factory) fn expected(&self) -> Option<&str> {
        match self {
            Self::Python(p) => p.expect.as_deref(),
            Self::Code(p) => p.expect.as_deref(),
        }
    }
    pub(in crate::factory) fn source(&self) -> &str {
        match self {
            Self::Python(p) => &p.python,
            Self::Code(p) => &p.code,
        }
    }
    pub(in crate::factory) fn tests(&self) -> Option<&str> {
        match self {
            Self::Python(p) => p.tests.as_deref(),
            Self::Code(p) => p.tests.as_deref(),
        }
    }
    pub(in crate::factory) fn language(&self) -> Value {
        match self {
            Self::Python(_) => json!("python"),
            Self::Code(p) => json!(p.language),
        }
    }
    fn check(&self, cfg: &Config) -> Result<(), String> {
        match self {
            Self::Python(_) if !cfg.inline_python => Err("inline_python_disabled".into()),
            Self::Code(p) if !cfg.inline_languages.contains(&p.language) => {
                Err("inline_language_disabled".into())
            }
            _ => Ok(()),
        }
    }
    pub(in crate::factory) fn validate(&self, home: &Home) -> Result<(), String> {
        let cfg = config(home)?;
        self.check(&cfg)?;
        if let Some(session) = self.session() {
            session.validate(home)?
        }
        cfg.backend.cli()
    }
    pub(in crate::factory) fn compiled(&self) -> bool {
        matches!(
            self,
            Self::Code(Code {
                language: Language::Rust | Language::Go,
                ..
            })
        )
    }
    pub(in crate::factory) fn execute(
        &self,
        home: &Home,
        dir: &Path,
        name: &str,
        stage: &str,
    ) -> Result<String, String> {
        let cfg = config(home)?;
        self.check(&cfg)?;
        let env = read(&state_path(dir, name)?)?;
        env.verify(&cfg)?;
        if env.phase != Phase::Empty {
            return Err("fresh_sandbox_required".into());
        }
        let gw = env.client();
        let (lang, input) = match self {
            Self::Python(p) => (None, &p.input),
            Self::Code(p) => (Some(p.language), &p.input),
        };
        use Language::*;
        if stage == "upload" {
            let (source, test) = match lang {
                None => ("worker.py", "test_worker.py"),
                Some(Node) => ("worker.js", "test_worker.js"),
                Some(Go) => ("worker.go", "worker_test.go"),
                Some(Rust) => ("worker.rs", "test_worker.rs"),
            };
            let temp = tempfile::tempdir().map_err(error)?;
            for (file, data) in [(source, Some(self.source())), (test, self.tests())] {
                if let Some(text) = data {
                    let path = temp.path().join(file);
                    fs::write(&path, text).map_err(error)?;
                    gw.upload(&env.sandbox, &path, &format!("{ROOT}/{file}"))?;
                }
            }
            return Ok("uploaded".into());
        }
        let run = |args: &[&str]| {
            gw.exec(
                &env.sandbox,
                ROOT,
                args,
                (stage == "run").then_some(input.as_str()),
            )
        };
        match (lang, stage) {
            (None, "test") => run(&["python3", "-E", "-s", "-c", PYTHON_TEST]),
            (None, "run") => run(&["python3", "-E", "-s", "worker.py"]),
            (Some(Node), "test") => tested(
                run(&["node", "--test", "--test-reporter=tap", "test_worker.js"])?,
                &Builder::Node,
            ),
            (Some(Node), "run") => run(&["node", "worker.js"]),
            (Some(Rust), "test") => {
                run(&[
                    "rustc",
                    "--edition=2021",
                    "--test",
                    "test_worker.rs",
                    "-o",
                    "worker-tests",
                ])?;
                tested(
                    run(&["./worker-tests", "--test-threads=1"])?,
                    &Builder::Rust,
                )
            }
            (Some(Rust), "build") => run(&["rustc", "--edition=2021", "worker.rs", "-o", "worker"]),
            (Some(Go), "test" | "build") => {
                let mut args = vec![
                    "env",
                    "GOCACHE=/tmp/go-cache",
                    "GOPATH=/tmp/go",
                    "GOTMPDIR=/workspace",
                    "GOTOOLCHAIN=local",
                    "GOPROXY=off",
                    "CGO_ENABLED=0",
                    "GO111MODULE=off",
                    "go",
                ];
                if stage == "test" {
                    args.extend([
                        "test",
                        "-v",
                        "-p=1",
                        "-count=1",
                        "worker.go",
                        "worker_test.go",
                    ]);
                    tested(run(&args)?, &Builder::Go)
                } else {
                    args.extend(["build", "-p=1", "-o", "worker", "worker.go"]);
                    run(&args)
                }
            }
            (Some(Rust | Go), "run") => run(&["./worker"]),
            _ => Err("invalid_inline_stage".into()),
        }
    }
}

pub(super) fn tested(output: String, builder: &Builder) -> Result<String, String> {
    let passed = match builder {
        Builder::Node => output
            .lines()
            .any(|s| s.starts_with("ok ") && !s.contains("# SKIP") && !s.contains("# TODO")),
        Builder::Go => output.lines().any(|s| s.starts_with("--- PASS: ")),
        Builder::Rust => output.lines().any(|s| {
            s.strip_prefix("test result: ok. ")
                .and_then(|v| v.split_once(" passed"))
                .and_then(|(n, _)| n.parse::<usize>().ok())
                .is_some_and(|n| n > 0)
        }),
        _ => true,
    };
    if !passed {
        return Err("no_tests_executed".into());
    }
    Ok(output)
}
