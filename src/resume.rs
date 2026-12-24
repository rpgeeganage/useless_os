use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

static CLAIM: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Job {
    pub key: String,
    pub payload: String,
    pub state: String,
    pub output: Option<String>,
}

pub fn path(root: &Path) -> PathBuf {
    root.join("jobs.json")
}

pub fn key(caller: &str, protocol: &str, message_id: &str) -> String {
    format!("{caller}:{protocol}:{message_id}")
}

pub fn submit(root: &Path, key: &str, payload: &str, crash: &str) -> Result<Job, String> {
    let _guard = CLAIM.lock().unwrap_or_else(|err| err.into_inner());
    let mut jobs = load(root);
    if let Some(existing) = jobs.get(key) {
        if existing.payload != payload {
            return Ok(Job {
                key: key.into(),
                payload: payload.into(),
                state: "conflict".into(),
                output: None,
            });
        }
        if existing.state == "verified" {
            return Ok(existing.clone());
        }
        return reconcile(root, existing.clone());
    }
    let mut job = Job {
        key: key.into(),
        payload: payload.into(),
        state: "accepted".into(),
        output: None,
    };
    jobs.insert(key.into(), job.clone());
    save(root, &jobs)?;
    if crash == "before" {
        job.state = "uncertain".into();
        jobs.insert(key.into(), job.clone());
        save(root, &jobs)?;
        return Ok(job);
    }
    let output = root.join(format!("{}.txt", key.replace(':', "_")));
    fs::write(&output, payload).map_err(|err| err.to_string())?;
    job.output = Some(output.display().to_string());
    job.state = "running".into();
    jobs.insert(key.into(), job.clone());
    save(root, &jobs)?;
    if crash == "after_effect" {
        job.state = "uncertain".into();
        jobs.insert(key.into(), job.clone());
        save(root, &jobs)?;
        return Ok(job);
    }
    job.state = "verified".into();
    jobs.insert(key.into(), job.clone());
    save(root, &jobs)?;
    Ok(job)
}

fn reconcile(root: &Path, mut job: Job) -> Result<Job, String> {
    let output = root.join(format!("{}.txt", job.key.replace(':', "_")));
    if output.exists() {
        let bytes = fs::read_to_string(&output).unwrap_or_default();
        if bytes == job.payload {
            job.state = "verified".into();
        } else {
            job.state = "uncertain".into();
        }
    } else if job.state == "accepted" || job.state == "uncertain" {
        fs::write(&output, &job.payload).map_err(|err| err.to_string())?;
        job.output = Some(output.display().to_string());
        job.state = "verified".into();
    }
    let mut jobs = load(root);
    jobs.insert(job.key.clone(), job.clone());
    save(root, &jobs)?;
    Ok(job)
}

fn load(root: &Path) -> BTreeMap<String, Job> {
    fs::read_to_string(path(root))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save(root: &Path, jobs: &BTreeMap<String, Job>) -> Result<(), String> {
    fs::create_dir_all(root).map_err(|err| err.to_string())?;
    fs::write(path(root), serde_json::to_vec_pretty(jobs).unwrap()).map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "useless-f17-{}-{}",
            std::process::id(),
            hex::encode(rand::random::<[u8; 4]>())
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn f17_replay_does_not_duplicate() {
        let dir = root();
        let k = key("desk", "a2c", "m1");
        submit(&dir, &k, "report", "before").unwrap();
        let again = submit(&dir, &k, "report", "none").unwrap();
        assert_eq!(again.state, "verified");
        let files: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|item| item.path().extension().and_then(|ext| ext.to_str()) == Some("txt"))
            .collect();
        assert_eq!(files.len(), 1);
        let conflict = submit(&dir, &k, "other", "none").unwrap();
        assert_eq!(conflict.state, "conflict");
        let other = key("night", "a2c", "m1");
        let separate = submit(&dir, &other, "report", "none").unwrap();
        assert_eq!(separate.state, "verified");

        let after = root();
        let k2 = key("desk", "a2c", "m2");
        let crashed = submit(&after, &k2, "report", "after_effect").unwrap();
        assert_eq!(crashed.state, "uncertain");
        let recovered = submit(&after, &k2, "report", "none").unwrap();
        assert_eq!(recovered.state, "verified");
        let after_files: Vec<_> = fs::read_dir(&after)
            .unwrap()
            .flatten()
            .filter(|item| item.path().extension().and_then(|ext| ext.to_str()) == Some("txt"))
            .collect();
        assert_eq!(after_files.len(), 1);

        let done = root();
        let k3 = key("desk", "a2c", "m3");
        submit(&done, &k3, "report", "none").unwrap();
        let replayed = submit(&done, &k3, "report", "none").unwrap();
        assert_eq!(replayed.state, "verified");

        let concurrent = root();
        let k4 = key("desk", "a2c", "m4");
        let a = concurrent.clone();
        let b = concurrent.clone();
        let key_a = k4.clone();
        let key_b = k4.clone();
        let t1 = std::thread::spawn(move || submit(&a, &key_a, "report", "none").unwrap());
        let t2 = std::thread::spawn(move || submit(&b, &key_b, "report", "none").unwrap());
        let _ = t1.join().unwrap();
        let _ = t2.join().unwrap();
        let concurrent_files: Vec<_> = fs::read_dir(&concurrent)
            .unwrap()
            .flatten()
            .filter(|item| item.path().extension().and_then(|ext| ext.to_str()) == Some("txt"))
            .collect();
        assert_eq!(concurrent_files.len(), 1);
        let _ = fs::remove_dir_all(dir);
        let _ = fs::remove_dir_all(after);
        let _ = fs::remove_dir_all(done);
        let _ = fs::remove_dir_all(concurrent);
    }
}
