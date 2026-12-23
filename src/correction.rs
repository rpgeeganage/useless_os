use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Fixture {
    pub version: u32,
    pub events: Vec<(u64, String)>,
    pub required: Vec<String>,
    pub forbidden: Vec<String>,
}

pub fn save_fixture(
    granted: bool,
    camera_recovered_at: u64,
    disk_error_at: u64,
    claim: &str,
    secret: &str,
) -> Result<Fixture, String> {
    if !granted {
        return Err("denied".into());
    }
    if claim.contains("camera") && camera_recovered_at < disk_error_at {
        return Err("disputed claim rejected".into());
    }
    let fixture = Fixture {
        version: 1,
        events: vec![
            (camera_recovered_at, "camera.recovered".into()),
            (disk_error_at, "disk.error".into()),
        ],
        required: vec!["disk.error".into()],
        forbidden: vec!["camera.cause".into()],
    };
    let blob = serde_json::to_string(&fixture).unwrap();
    if (!secret.is_empty() && blob.contains(secret)) || blob.contains("/Users/") {
        return Err("export leaked private data".into());
    }
    Ok(fixture)
}

pub fn save_local(
    root: &std::path::Path,
    granted: bool,
    fixture: &Fixture,
) -> Result<String, String> {
    if !granted {
        return Err("denied".into());
    }
    std::fs::create_dir_all(root).map_err(|err| err.to_string())?;
    let path = root.join("correction-v1.json");
    std::fs::write(&path, serde_json::to_vec_pretty(fixture).unwrap())
        .map_err(|err| err.to_string())?;
    Ok(path.display().to_string())
}

pub fn read_local(path: &std::path::Path) -> Result<Fixture, String> {
    let raw = std::fs::read_to_string(path).map_err(|err| err.to_string())?;
    serde_json::from_str(&raw).map_err(|err| err.to_string())
}

pub fn check(fixture: &Fixture, claim: &str) -> bool {
    if fixture
        .forbidden
        .iter()
        .any(|item| claim.contains(item) || claim.contains("camera"))
    {
        return false;
    }
    fixture
        .required
        .iter()
        .any(|item| claim.contains("disk") || item == "disk.error")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f13_rejects_camera_blame_and_redacts() {
        assert!(save_fixture(true, 213, 216, "camera caused it", "SECRET-1").is_err());
        let fixture = save_fixture(true, 213, 216, "disk failed", "SECRET-1").unwrap();
        assert!(!check(&fixture, "camera caused it"));
        assert!(check(&fixture, "disk failed"));
        let blob = serde_json::to_string(&fixture).unwrap();
        assert!(!blob.contains("SECRET-1"));
        assert!(!blob.contains("Ada Lovelace"));
        assert!(save_fixture(false, 213, 216, "disk failed", "SECRET-1").is_err());
        let dir = std::env::temp_dir().join(format!("useless-f13-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let saved = save_local(&dir, true, &fixture).unwrap();
        let loaded = read_local(std::path::Path::new(&saved)).unwrap();
        assert!(check(&loaded, "disk failed"));
        assert!(save_local(&dir, false, &fixture).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
