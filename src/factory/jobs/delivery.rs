//! Explicit, idempotent publication of a signed change. Never run a checkout,
//! merge, force-push, or pass credentials to a worker or to a model.
use super::{error, evidence, lease, managed, workflow, Job};
use crate::{
    bundle::Bundle,
    caller,
    state::{write_private, Home},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    fs,
    io::{Seek, Write},
    path::Path,
    process::Command,
    time::Duration,
};

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Destination {
    git: Option<String>,
    github: Option<String>,
    branch: String,
    callers: Vec<String>,
}
impl Destination {
    pub fn validate(&self, source: &managed::Project) -> Result<(), String> {
        let valid = match (&self.git, &self.github) {
            (Some(p), None) => Path::new(p).is_absolute() && source.repo.starts_with("local:"),
            (None, Some(repo)) => managed::github_path(&source.repo) == Some(repo.as_str()),
            _ => false,
        };
        if !valid
            || !managed::valid_part(&self.branch)
            || self.branch.contains("..")
            || self.callers.is_empty()
        {
            return Err("invalid_publish_destination".into());
        }
        Ok(())
    }
}

pub(super) fn authorized(dest: &Destination) -> bool {
    use crate::context::Origin;
    let scope = match (caller::current_origin(), caller::current_caller()) {
        (Some(Origin::Direct), None) => "operator".into(),
        (Some(Origin::A2c), Some(id)) => format!("caller-{id}"),
        _ => return false,
    };
    dest.callers.contains(&scope)
}

fn invoke(mut cmd: Command, data: &str) -> Result<String, String> {
    let mut input = tempfile::tempfile().map_err(error)?;
    input.write_all(data.as_bytes()).map_err(error)?;
    input.rewind().map_err(error)?;
    crate::process::worker_output(
        {
            cmd.env("PATH", "/usr/bin:/bin");
            cmd
        },
        Duration::from_secs(30),
        128 * 1024,
        input.into(),
    )
    .map(|s| s.trim().into())
    .map_err(|_| "publication_command_failed".into())
}

fn local(
    repo: &str,
    base: &str,
    revision: &str,
    branch: &str,
    patch: &str,
) -> Result<Value, String> {
    let temp = tempfile::tempdir().map_err(error)?;
    let git = |args: &[&str], input: &str| {
        let mut cmd = Command::new("git");
        cmd.env_clear()
            .current_dir(temp.path())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_INDEX_FILE", temp.path().join("index"))
            .env("GIT_AUTHOR_NAME", "Useless OS")
            .env("GIT_AUTHOR_EMAIL", "factory@localhost")
            .env("GIT_COMMITTER_NAME", "Useless OS")
            .env("GIT_COMMITTER_EMAIL", "factory@localhost")
            .args(["-c", "core.hooksPath=/dev/null", "--git-dir", repo])
            .args(args);
        invoke(cmd, input)
    };
    if git(&["rev-parse", "--is-bare-repository"], "")? != "true" {
        return Err("bare_repository_required".into());
    }
    let base_ref = format!("refs/heads/{base}");
    if git(&["rev-parse", "--verify", &base_ref], "")? != revision {
        return Err("base_changed".into());
    }
    git(&["read-tree", revision], "")?;
    git(&["apply", "--cached", "--whitespace=nowarn", "-"], patch)?;
    let tree = git(&["write-tree"], "")?;
    let reference = format!("refs/heads/{branch}");
    let commit = match git(&["rev-parse", "--verify", &reference], "") {
        Ok(head) => {
            if git(&["show", "-s", "--format=%T:%P", &head], "")? != format!("{tree}:{revision}") {
                return Err("publication_branch_conflict".into());
            }
            head
        }
        Err(_) => {
            let commit = git(
                &["commit-tree", &tree, "-p", revision],
                "Verified Useless OS change\n",
            )?;
            git(&["update-ref", &reference, &commit, ""], "")?;
            commit
        }
    };
    Ok(json!({"status":"published","branch":branch,"commit":commit}))
}

fn github<F>(
    api: F,
    repo: &str,
    base: &str,
    source: &managed::Project,
    branch: &str,
    artifact: &evidence::Artifact,
) -> Result<Value, String>
where
    F: Fn(&str, Option<Value>) -> Result<Value, String>,
{
    let get = |path: &str| api(path, None);
    if get(&format!("git/ref/heads/{base}"))?["object"]["sha"] != source.revision {
        return Err("base_changed".into());
    }
    let tree = get(&format!("git/commits/{}", source.revision))?["tree"]["sha"]
        .as_str()
        .ok_or("base_tree_missing")?
        .to_owned();
    // Preserve executable flags. Never infer a regular file from an incomplete tree.
    let original = get(&format!("git/trees/{tree}?recursive=1"))?;
    if original["truncated"] != false {
        return Err("incomplete_source_tree".into());
    }
    let prior = original["tree"].as_array().ok_or("invalid_source_tree")?;
    let entries = artifact
        .files
        .iter()
        .map(|(name, text)| {
            let path = if source.subdir.is_empty() {
                name.clone()
            } else {
                format!("{}/{name}", source.subdir)
            };
            let mode = match prior.iter().find(|entry| entry["path"] == path) {
                None if text.is_none() => return Err("delete_source_missing"),
                None if artifact.executable.contains(name) => "100755",
                None => "100644",
                Some(entry) => match entry["mode"].as_str() {
                    Some(mode @ ("100644" | "100755")) => mode,
                    _ => return Err("unsupported_file_mode"),
                },
            };
            Ok(if let Some(content) = text {
                json!({"path":path,"mode":mode,"type":"blob","content":content})
            } else {
                json!({"path":path,"mode":mode,"type":"blob","sha":null})
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let updated = api("git/trees", Some(json!({"base_tree":tree,"tree":entries})))?;
    let sha = updated["sha"].as_str().ok_or("tree_missing")?;
    let reference = format!("refs/heads/{branch}");
    let refs = get(&format!("git/matching-refs/heads/{branch}"))?;
    let refs = refs.as_array().ok_or("invalid_ref_list")?;
    if let Some(existing) = refs.iter().find(|r| r["ref"] == reference) {
        let head = existing["object"]["sha"].as_str().ok_or("head_missing")?;
        let commit = get(&format!("git/commits/{head}"))?;
        if commit["tree"]["sha"] != sha
            || commit["parents"][0]["sha"] != source.revision
            || !commit["parents"][1].is_null()
        {
            return Err("publication_branch_conflict".into());
        }
    } else {
        let commit = api(
            "git/commits",
            Some(
                json!({"message":"Verified Useless OS change","tree":sha,"parents":[source.revision]}),
            ),
        )?;
        api(
            "git/refs",
            Some(json!({"ref":reference,"sha":commit["sha"].as_str().ok_or("missing_commit")?})),
        )?;
    }
    let owner = repo.split_once('/').ok_or("invalid_repo")?.0;
    let found = get(&format!(
        "pulls?state=all&head={owner}:{branch}&base={base}"
    ))?;
    let pr = if let Some(existing) = found.as_array().ok_or("invalid_pr_list")?.first() {
        existing.clone()
    } else {
        api(
            "pulls",
            Some(
                json!({"title":"Verified Useless OS change","draft":true,"head":branch,"base":base,
            "body":format!("Automated candidate. Verify the patch against the signed job receipt before merging.\n\nPatch SHA-256: {}",evidence::hash(artifact.patch.as_bytes()))}),
            ),
        )?
    };
    if pr["draft"] != true || pr["state"] != "open" {
        return Err("open_draft_required".into());
    }
    Ok(
        json!({"status":"published","branch":branch,"pull_request":pr["html_url"].as_str().ok_or("pull_request_unconfirmed")?,
        "draft":pr["draft"],"state":pr["state"]}),
    )
}

pub(super) fn publish(
    home: &Home,
    bundle: &Bundle,
    job: &Job,
    artifact: &evidence::Artifact,
    digest: &str,
) -> Result<Value, String> {
    if !bundle.policy.allows("factory.artifacts")
        || job.report["tool"] != "factory.execute"
        || digest != evidence::hash(artifact.patch.as_bytes())
    {
        return Err("explicit_verified_patch_required".into());
    }
    let _lock =
        lease(&job.path.with_extension("publish-lock"))?.ok_or("publication_in_progress")?;
    let (spec, hash) = workflow::load(
        home,
        job.report["pipeline"].as_str().ok_or("pipeline_missing")?,
    )?;
    let dest = spec
        .publish
        .as_ref()
        .filter(|d| authorized(d))
        .ok_or("publication_denied")?;
    if hash != job.report["workflow_sha256"] {
        return Err("workflow_changed".into());
    }
    evidence::check_publication(home, bundle, artifact)?;
    let receipt = job.path.with_extension("published");
    if receipt.exists() {
        return serde_json::from_slice(&fs::read(receipt).map_err(error)?).map_err(error);
    }
    managed::validate_job(home, bundle, Some(&spec.source))?;
    let branch = format!(
        "factory/fix-{}-{}",
        &spec.source.revision[..10],
        &digest[..16]
    );
    let result = if let Some(path) = &dest.git {
        let tmp = tempfile::tempdir().map_err(error)?;
        if spec
            .source
            .snapshot(home, bundle, &tmp.path().join("source.tar.gz"))?
            != job.report["source_sha256"]
        {
            return Err("source_changed".into());
        }
        local(
            path,
            &dest.branch,
            &spec.source.revision,
            &branch,
            &artifact.patch,
        )?
    } else {
        if !bundle.policy.allows("net.fetch") || !bundle.policy.allows_host("api.github.com") {
            return Err("publication_network_denied".into());
        }
        let token = workflow::device_file(home, "factory/github.token", 4096)?;
        let token = std::str::from_utf8(&token)
            .map_err(|_| "invalid_publish_token")?
            .trim();
        if token.is_empty() {
            return Err("missing_publish_token".into());
        }
        let repo = dest.github.as_deref().ok_or("missing_repo")?;
        let config = tempfile::tempdir().map_err(error)?;
        let api = |path: &str, body: Option<Value>| {
            let mut cmd = Command::new("gh");
            cmd.env_clear()
                .env("GH_TOKEN", token)
                .env("GH_CONFIG_DIR", config.path())
                .env("GH_NO_UPDATE_NOTIFIER", "1")
                .env("GH_PROMPT_DISABLED", "1")
                .args([
                    "api",
                    "--hostname",
                    "github.com",
                    &format!("repos/{repo}/{path}"),
                ]);
            if path.ends_with("?recursive=1") {
                cmd.args([
                    "--jq",
                    "{truncated: .truncated, tree: [.tree[] | {path: .path, mode: .mode}]}",
                ]);
            }
            let payload = if let Some(body) = body {
                cmd.args(["--method", "POST", "--input", "-"]);
                body.to_string()
            } else {
                String::new()
            };
            serde_json::from_str(&invoke(cmd, &payload)?)
                .map_err(|_| "invalid_github_response".into())
        };
        github(api, repo, &dest.branch, &spec.source, &branch, artifact)?
    };
    write_private(&receipt, &result.to_string()).map_err(error)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publication_requires_an_explicit_scope_and_origin() {
        use crate::context::Origin;
        let dest = Destination {
            git: Some("/srv/project.git".into()),
            github: None,
            branch: "main".into(),
            callers: vec!["operator".into(), "caller-builder".into()],
        };
        let check = |origin, id: Option<&str>| {
            caller::with_origin(origin, || {
                caller::with_caller(id.map(str::to_owned), || authorized(&dest))
            })
        };
        assert!(check(Origin::Direct, None));
        assert!(check(Origin::A2c, Some("builder")));
        assert!(!check(Origin::A2c, None));
        assert!(!check(Origin::A2c, Some("another")));
        assert!(!check(Origin::A2A, Some("builder")));
        assert!(!check(Origin::OwnerChat, None));
    }

    #[test]
    fn github_creates_one_draft_preserves_permissions_and_never_overwrites_refs() {
        let source:managed::Project=serde_json::from_value(json!({"repo":"https://github.com/acme/example","revision":"base","backend":"docker","build":"python","subdir":"app"})).unwrap();
        let artifact:evidence::Artifact=serde_json::from_value(json!({"files":{"worker.py":"fix","gone.py":null,"new.py":"moved"},"executable":["new.py"],"patch":"sample","signature":"","public_key":"","payload":"","sbom":null})).unwrap();
        let exercise = |mode: &str| {
            let pr = json!({"draft": mode != "ready","state": if mode=="closed" {"closed"} else {"open"},"html_url":"https://github.com/acme/example/pull/1"});
            let api = |path: &str, body: Option<Value>| {
                let write = body.is_some();
                let args = body.unwrap_or_default();
                let creating = mode == "create";
                Ok(match (path, write) {
                    ("git/ref/heads/main", false) => {
                        json!({"object":{"sha": if mode=="moved"{"new"}else{"base"}}})
                    }
                    ("git/commits/base", false) => json!({"tree":{"sha":"original"}}),
                    ("git/trees/original?recursive=1", false) => {
                        json!({"truncated":mode=="incomplete","tree":[{"path":"app/worker.py","mode":"100755"},{"path":"app/gone.py","mode":"100755"}]})
                    }
                    ("git/trees", true) => {
                        assert_eq!(
                            args,
                            json!({"base_tree":"original","tree":[{"path":"app/gone.py","sha":null,"mode":"100755","type":"blob"},{"path":"app/new.py","content":"moved","mode":"100755","type":"blob"},{"path":"app/worker.py","content":"fix","mode":"100755","type":"blob"}]})
                        );
                        json!({"sha":"updated"})
                    }
                    ("git/matching-refs/heads/factory/fix", false) => {
                        if creating {
                            json!([])
                        } else {
                            json!([{"ref":"refs/heads/factory/fix","object":{"sha":"tip"}}])
                        }
                    }
                    ("git/commits/tip", false) => {
                        json!({"parents":[{"sha":"base"}],"tree":{"sha":if mode=="conflict"{"other"}else{"updated"}}})
                    }
                    ("git/commits", true) if creating => {
                        assert_eq!(args["parents"], json!(["base"]));
                        json!({"sha":"tip"})
                    }
                    ("git/refs", true) if creating => {
                        assert_eq!(args, json!({"sha":"tip","ref":"refs/heads/factory/fix"}));
                        json!({})
                    }
                    ("pulls?state=all&head=acme:factory/fix&base=main", false) => {
                        if creating {
                            json!([])
                        } else {
                            json!([pr])
                        }
                    }
                    ("pulls", true) if creating => {
                        assert_eq!(args["draft"], true);
                        assert_eq!(args["head"], "factory/fix");
                        assert_eq!(args["base"], "main");
                        pr.clone()
                    }
                    _ => panic!("unexpected API call to {path}"),
                })
            };
            github(
                api,
                "acme/example",
                "main",
                &source,
                "factory/fix",
                &artifact,
            )
        };
        let created = exercise("create").unwrap();
        assert_eq!(created["draft"], true);
        assert_eq!(exercise("retry").unwrap(), created);
        assert_eq!(exercise("moved").unwrap_err(), "base_changed");
        for mode in ["ready", "closed"] {
            assert_eq!(exercise(mode).unwrap_err(), "open_draft_required");
        }
        assert_eq!(
            exercise("incomplete").unwrap_err(),
            "incomplete_source_tree"
        );
        assert_eq!(
            exercise("conflict").unwrap_err(),
            "publication_branch_conflict"
        );
    }
}
