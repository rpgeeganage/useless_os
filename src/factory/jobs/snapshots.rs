//! Release inputs live outside workspaces and public artifacts. A signed digest
//! authenticates each blob before use. Current policy still controls execution.
use super::*;

pub(in crate::factory) fn root(dir: &Path, program: &str) -> Result<PathBuf, String> {
    name_of(Some(program))?;
    paths::confined_join(dir, Path::new(&format!("snapshots/{program}")))
}

pub(super) fn prune(
    dir: &Path,
    program: &str,
    age: u64,
    keep: &std::collections::BTreeSet<String>,
) -> Result<Value, String> {
    let root = root(dir, program)?;
    let mut count = 0;
    let mut bytes = 0u64;
    if root.try_exists().map_err(error)? {
        for entry in fs::read_dir(&root).map_err(error)? {
            let entry = entry.map_err(error)?;
            let key = entry.file_name().to_string_lossy().to_string();
            if keep.contains(&key) || key.len() != 64 {
                continue;
            }
            let path = blob(&root, &key)?;
            let meta = fs::symlink_metadata(&path).map_err(error)?;
            if !meta.is_file()
                || meta
                    .modified()
                    .map_err(error)?
                    .elapsed()
                    .map_err(error)?
                    .as_millis()
                    < u128::from(age)
            {
                continue;
            }
            fs::remove_file(&path).map_err(error)?;
            count += 1;
            bytes += meta.len();
        }
    }
    Ok(json!({"removed":count,"freed_bytes":bytes}))
}

pub(in crate::factory) fn blob(dir: &Path, hash: &str) -> Result<PathBuf, String> {
    if hash.len() != 64
        || !hash
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    {
        return Err("invalid_snapshot_digest".into());
    }
    paths::confined_join(dir, Path::new(hash))
}

pub(in crate::factory) fn put(
    dir: &Path,
    hash: &str,
    bytes: &[u8],
    cap: Option<u64>,
) -> Result<(), String> {
    if evidence::hash(bytes) != hash {
        return Err("snapshot_changed".into());
    }
    fs::create_dir_all(dir).map_err(error)?;
    let _guard = lease(&dir.join("storage.lock"))?.ok_or("factory_busy")?;
    let path = blob(dir, hash)?;
    if path.exists() {
        if crate::factory::digest(&path)? != hash {
            return Err("snapshot_changed".into());
        }
        return Ok(());
    }
    if let Some(cap) = cap {
        let mut total = bytes.len() as u64;
        for e in fs::read_dir(dir).map_err(error)? {
            total = total.saturating_add(e.map_err(error)?.metadata().map_err(error)?.len());
        }
        if total > cap {
            return Err("storage_budget_exhausted".into());
        }
    }
    crate::state::write_atomic_bytes(&path, bytes).map_err(error)
}

pub(super) fn store(
    home: &Home,
    dir: &Path,
    spec: &workflow::Spec,
    archive: &Path,
    program: &str,
    job: &Job,
) -> Result<Value, String> {
    let data = serde_json::to_vec(spec).map_err(error)?;
    let spec_hash = evidence::hash(&data);
    let source = job.report["source_sha256"]
        .as_str()
        .ok_or("missing_digest")?;
    let cap = controller::snapshot_cap(home, program)?;
    let dir = &root(dir, program)?;
    put(dir, source, &fs::read(archive).map_err(error)?, cap)?;
    put(dir, &spec_hash, &data, cap)?;
    Ok(
        json!({"program":program,"definition":spec_hash,"dependencies":managed::dependency_pins(home)?}),
    )
}

pub(super) fn open(
    dir: &Path,
    program: &str,
    descriptor: &Value,
    job: &Job,
) -> Result<(workflow::Spec, PathBuf), String> {
    if descriptor["program"] != program {
        return Err("snapshot_wrong_program".into());
    }
    let dir = &root(dir, program)?;
    let key = descriptor["definition"]
        .as_str()
        .ok_or("snapshot_missing")?;
    let path = blob(dir, key)?;
    if fs::metadata(&path).map_err(error)?.len() > 262144 {
        return Err("invalid_snapshot".into());
    }
    let bytes = fs::read(path).map_err(error)?;
    if evidence::hash(&bytes) != key {
        return Err("snapshot_changed".into());
    }
    let spec: workflow::Spec = serde_json::from_slice(&bytes).map_err(|_| "invalid_snapshot")?;
    let hash = job.report["source_sha256"]
        .as_str()
        .ok_or("missing_digest")?;
    let archive = blob(dir, hash)?;
    if crate::factory::digest(&archive)? != hash {
        return Err("snapshot_changed".into());
    }
    Ok((spec, archive))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blobs_are_immutable_and_scoped() {
        let t = tempfile::tempdir().unwrap();
        let dir = &root(t.path(), "app").unwrap();
        assert!(blob(dir, "../source").is_err());
        let key = evidence::hash(b"before");
        assert_eq!(
            put(dir, &key, b"before", Some(5)).unwrap_err(),
            "storage_budget_exhausted"
        );
        put(dir, &key, b"before", Some(6)).unwrap();
        let keep = std::collections::BTreeSet::from([key.clone()]);
        assert_eq!(prune(t.path(), "app", 0, &keep).unwrap()["removed"], 0);
        put(dir, &key, b"before", None).unwrap();
        assert!(put(dir, &key, b"after", None).is_err());
        fs::write(blob(dir, &key).unwrap(), b"modified").unwrap();
        assert_eq!(
            put(dir, &key, b"before", None).unwrap_err(),
            "snapshot_changed"
        );
    }
}
