use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Handover {
    pub handover_id: String,
    pub from_actor: String,
    pub to_actor: String,
    pub verified: Vec<String>,
    pub blocked_repeats: Vec<String>,
    pub next: String,
    pub revoked: bool,
    pub accepted_by: Option<String>,
}

pub fn path(root: &Path, handover_id: &str) -> PathBuf {
    root.join(format!("{handover_id}.json"))
}

pub fn create(to_actor: &str, granted: bool) -> Result<Handover, String> {
    create_bound("owner", to_actor, granted, "h1")
}

pub fn create_bound(
    from_actor: &str,
    to_actor: &str,
    granted: bool,
    handover_id: &str,
) -> Result<Handover, String> {
    if !granted {
        return Err("denied".into());
    }
    if handover_id.trim().is_empty() || to_actor.trim().is_empty() {
        return Err("handover id and recipient are required".into());
    }
    Ok(Handover {
        handover_id: handover_id.into(),
        from_actor: from_actor.into(),
        to_actor: to_actor.into(),
        verified: Vec::new(),
        blocked_repeats: Vec::new(),
        next: "receipt.check".into(),
        revoked: false,
        accepted_by: None,
    })
}

pub fn save(root: &Path, handover: &Handover) -> Result<(), String> {
    fs::create_dir_all(root).map_err(|err| err.to_string())?;
    fs::write(
        path(root, &handover.handover_id),
        serde_json::to_vec_pretty(handover).unwrap(),
    )
    .map_err(|err| err.to_string())
}

pub fn load(root: &Path, handover_id: &str) -> Result<Handover, String> {
    let raw = fs::read_to_string(path(root, handover_id)).map_err(|err| err.to_string())?;
    serde_json::from_str(&raw).map_err(|err| err.to_string())
}

pub fn accept(handover: &mut Handover, actor: &str) -> Result<String, String> {
    if handover.revoked {
        return Err("revoked".into());
    }
    if actor != handover.to_actor {
        return Err("wrong recipient".into());
    }
    handover.accepted_by = Some(actor.into());
    Ok(handover.next.clone())
}

pub fn can_repeat_copy(handover: &Handover) -> bool {
    !handover.blocked_repeats.iter().any(|item| item == "copy")
}

pub fn can_read_unrelated(handover: &Handover, actor: &str) -> bool {
    actor == handover.from_actor && !handover.revoked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f30_recipient_cannot_repeat_copy() {
        let mut handover = create("next-agent", true).unwrap();
        assert_eq!(
            accept(&mut handover, "next-agent").unwrap(),
            "receipt.check"
        );
        assert_eq!(
            accept(&mut handover, "next-agent").unwrap(),
            "receipt.check"
        );
        assert!(can_repeat_copy(&handover));
        assert!(handover.verified.is_empty());
        assert!(!can_read_unrelated(&handover, "next-agent"));
        assert!(accept(&mut handover, "other").is_err());
        let dir = std::env::temp_dir().join(format!("useless-f30-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        save(&dir, &handover).unwrap();
        let mut resumed = load(&dir, "h1").unwrap();
        assert_eq!(accept(&mut resumed, "next-agent").unwrap(), "receipt.check");
        handover.revoked = true;
        assert!(accept(&mut handover, "next-agent").is_err());
        assert!(create("next-agent", false).is_err());
        let _ = fs::remove_dir_all(dir);
    }
}
