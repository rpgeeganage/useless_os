//! Internal deployment job. A shared volume is untrusted transport. A hit
//! must match a worker already attested locally for this exact caller.
use super::*;
use managed::workspace::Workspace;
use std::io::Read;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Invocation {
    pub isolation: crate::factory::Isolation,
    change: String,
    pipeline: String,
    input: String,
    pub expect: Option<String>,
}

fn cache_key(r: &Value, profile: &str) -> String {
    evidence::hash(
        json!([
            std::env::consts::ARCH,
            profile,
            r["policy_sha256"],
            r["workflow_sha256"],
            r["source_sha256"],
            r["artifact_sha256"],
            r["worker_sha256"]
        ])
        .to_string()
        .as_bytes(),
    )
}

fn cached(root: &Path, key: &str, digest: &str) -> Result<Option<Vec<u8>>, String> {
    let path = Path::new(key);
    if !paths::confined_join(root, path)?
        .try_exists()
        .map_err(error)?
    {
        return Ok(None);
    }
    let mut bytes = vec![];
    paths::open_read(root, path)?
        .take(8388609)
        .read_to_end(&mut bytes)
        .map_err(error)?;
    if bytes.len() > 8388608 || evidence::hash(&bytes) != digest {
        return Err("cache_digest_mismatch".into());
    }
    Ok(Some(bytes))
}

impl Invocation {
    pub(super) fn validate(&self, home: &Home, bundle: &Bundle) -> Result<(), String> {
        name_of(Some(&self.change))?;
        if self.input.len() > 8192 || self.expect.as_ref().is_some_and(|s| s.len() > 8192) {
            return Err("invalid_invocation".into());
        }
        for tool in [
            "factory.rollout",
            "factory.artifacts",
            "factory.status",
            "factory.build",
            "factory.run",
            "sandbox.create",
            "sandbox.remove",
        ] {
            controller::guard(home, bundle, tool)?;
        }
        managed::validate_job(
            home,
            bundle,
            Some(&workflow::load(home, &self.pipeline)?.0.source),
        )
    }
    pub(super) fn run(
        &self,
        job: &mut Job,
        home: &Home,
        bundle: &Bundle,
        dir: &Path,
    ) -> Result<String, String> {
        let (spec, hash) = workflow::load(home, &self.pipeline)?;
        let original = Job::inspect(&paths::confined_join(
            dir,
            Path::new(&format!("jobs/{}.json", self.change)),
        )?)?;
        let artifact = evidence::verified(home, &original)?;
        evidence::check_publication(home, bundle, &artifact)?;
        let report = &original.report;
        if report["pipeline"] != self.pipeline || report["workflow_sha256"] != hash {
            return Err("workflow_changed".into());
        }
        job.stage(home, bundle, "factory.build")?;
        let temp = tempfile::tempdir().map_err(error)?;
        let archive = temp.path().join("source.tar.gz");
        if report["source_sha256"] != spec.source.snapshot(home, bundle, &archive)? {
            return Err("source_changed".into());
        }
        let env = Workspace::open(home, dir, &job.sandbox, &spec.source)?;
        env.prepare(&archive, &[], &artifact.files, &artifact.executable)?;
        let worker = report["worker_sha256"].as_str().ok_or("missing_digest")?;
        let build = spec.source.build_name();
        let share = spec.share_build
            && matches!(build.as_str(), Some("rust" | "go" | "make"))
            && spec.source.backend != managed::Backend::Openshell;
        let key = cache_key(report, &original.profile);
        let mut hit = false;
        let root = paths::confined_join(&home.root, Path::new("factory/build-cache"))?;
        if share {
            if let Some(bytes) = cached(&root, &key, worker)? {
                let file = temp.path().join("worker");
                crate::state::write_atomic_bytes(&file, &bytes).map_err(error)?;
                env.restore(&file)?;
                hit = true;
            }
        }
        if !hit {
            env.check("build")?;
        }
        if env.inventory(true)?["sha256"] != worker {
            return Err("worker_digest_mismatch".into());
        }
        if share {
            job.report["build_cache"] = json!(if hit {
                "hit"
            } else if let Ok(bytes) = env.capture() {
                if evidence::hash(&bytes) != worker {
                    return Err("worker_digest_mismatch".into());
                }
                crate::state::write_atomic_bytes(
                    &paths::confined_join(&root, Path::new(&key))?,
                    &bytes,
                )
                .map_err(error)?;
                "stored"
            } else {
                "bypassed"
            });
        }
        job.note("factory.build", "verified");
        job.stage(home, bundle, "factory.run")?;
        if workflow::load(home, &self.pipeline)?.1 != hash {
            return Err("workflow_changed".into());
        }
        let output = env.evaluate(&self.input)?;
        job.note("factory.run", "completed");
        Ok(output)
    }
}
