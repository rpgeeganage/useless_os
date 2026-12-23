use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Binding {
    pub binding_id: String,
    pub alias: String,
    pub recipient: String,
    pub cursor: u64,
    pub attached: bool,
    pub pending: Option<Arrival>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Arrival {
    pub arrival_id: String,
    pub cursor_end: u64,
    pub change_refs: Vec<u64>,
}

pub fn path(root: &Path) -> PathBuf {
    root.join("bindings.json")
}

pub fn register(root: &Path, alias: &str, recipient: &str) -> Result<Binding, String> {
    let mut all = load(root);
    let binding = Binding {
        binding_id: format!("bind-{alias}"),
        alias: alias.into(),
        recipient: recipient.into(),
        cursor: 0,
        attached: false,
        pending: None,
    };
    all.insert(alias.into(), binding.clone());
    save(root, &all)?;
    Ok(binding)
}

pub fn arrive(
    root: &Path,
    matches: &[&str],
    events_after: &[(u64, String)],
) -> Result<String, String> {
    if matches.len() > 1 {
        return Ok("ambiguous".into());
    }
    if matches.is_empty() {
        return Ok("unpaired".into());
    }
    let mut all = load(root);
    let Some(binding) = all.get_mut(matches[0]) else {
        return Ok("unpaired".into());
    };
    if binding.attached {
        return Ok("already-attached".into());
    }
    let refs: Vec<u64> = events_after
        .iter()
        .filter(|(seq, _)| *seq > binding.cursor)
        .map(|(seq, _)| *seq)
        .collect();
    let end = refs.last().copied().unwrap_or(binding.cursor);
    binding.attached = true;
    binding.pending = Some(Arrival {
        arrival_id: format!("arr-{}", binding.cursor + 1),
        cursor_end: end,
        change_refs: refs,
    });
    let out = serde_json::to_string(binding.pending.as_ref().unwrap()).unwrap();
    save(root, &all)?;
    Ok(out)
}

pub fn detach(root: &Path, alias: &str) -> Result<(), String> {
    let mut all = load(root);
    if let Some(binding) = all.get_mut(alias) {
        binding.attached = false;
    }
    save(root, &all)
}

pub fn ack(
    root: &Path,
    caller: &str,
    alias: &str,
    arrival_id: &str,
    cursor: u64,
) -> Result<(), String> {
    let mut all = load(root);
    let binding = all
        .get_mut(alias)
        .ok_or_else(|| "binding was not found".to_string())?;
    if binding.recipient != caller {
        return Err("cross-caller acknowledgement rejected".into());
    }
    let Some(pending) = binding.pending.clone() else {
        return Ok(());
    };
    if pending.arrival_id != arrival_id || cursor < pending.cursor_end {
        return Ok(());
    }
    binding.cursor = pending.cursor_end;
    binding.pending = None;
    save(root, &all)
}

fn load(root: &Path) -> BTreeMap<String, Binding> {
    fs::read_to_string(path(root))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save(root: &Path, all: &BTreeMap<String, Binding>) -> Result<(), String> {
    fs::create_dir_all(root).map_err(|err| err.to_string())?;
    fs::write(path(root), serde_json::to_vec_pretty(all).unwrap()).map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "useless-f03-{}-{}",
            std::process::id(),
            hex::encode(rand::random::<[u8; 4]>())
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn f03_ack_reconnect_and_second_home() {
        let a = home();
        let b = home();
        register(&a, "usb-1", "bench").unwrap();
        register(&b, "usb-1", "bench").unwrap();
        arrive(&a, &["usb-1"], &[]).unwrap();
        arrive(&a, &["usb-1"], &[]).unwrap();
        detach(&a, "usb-1").unwrap();
        let report = arrive(&a, &["usb-1"], &[(1, "note".into()), (2, "note".into())]).unwrap();
        assert!(
            report.contains("\"change_refs\":[1,2]") || report.contains("[1,2]"),
            "{report}"
        );
        let pending: Arrival = serde_json::from_str(&report).unwrap();
        assert_eq!(pending.change_refs, vec![1, 2]);
        detach(&a, "usb-1").unwrap();
        let again = arrive(&a, &["usb-1"], &[(1, "note".into()), (2, "note".into())]).unwrap();
        let pending2: Arrival = serde_json::from_str(&again).unwrap();
        assert_eq!(pending2.change_refs, vec![1, 2]);
        ack(
            &a,
            "bench",
            "usb-1",
            &pending2.arrival_id,
            pending2.cursor_end,
        )
        .unwrap();
        assert!(ack(
            &a,
            "other",
            "usb-1",
            &pending2.arrival_id,
            pending2.cursor_end
        )
        .is_err());
        assert_eq!(arrive(&a, &["usb-1", "usb-2"], &[]).unwrap(), "ambiguous");
        assert_eq!(arrive(&a, &[], &[]).unwrap(), "unpaired");
        let other = load(&b);
        assert_eq!(other.get("usb-1").unwrap().cursor, 0);
        let _ = fs::remove_dir_all(a);
        let _ = fs::remove_dir_all(b);
    }
}
