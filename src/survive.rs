use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Duty {
    pub duty_id: String,
    pub decision: String,
    pub limiting_resource: String,
    pub reason: String,
}

pub fn simulate(ram_kb: u64, disk_free: u64, model: bool) -> Vec<Duty> {
    let low_disk = disk_free < 256 * 1024 * 1024;
    let low_ram = ram_kb < 2 * 1024 * 1024;
    vec![
        Duty {
            duty_id: "auth".into(),
            decision: "keep".into(),
            limiting_resource: "none".into(),
            reason: "authorization stays active".into(),
        },
        Duty {
            duty_id: "preview".into(),
            decision: if low_ram || low_disk { "pause" } else { "keep" }.into(),
            limiting_resource: if low_disk {
                "disk"
            } else if low_ram {
                "ram"
            } else {
                "none"
            }
            .into(),
            reason: "optional views pause first".into(),
        },
        Duty {
            duty_id: "watch".into(),
            decision: if low_disk { "pause" } else { "keep" }.into(),
            limiting_resource: if low_disk { "disk" } else { "none" }.into(),
            reason: if low_disk {
                "watch cannot record evidence".into()
            } else {
                "watch can record".into()
            },
        },
        Duty {
            duty_id: "reason".into(),
            decision: if model { "keep" } else { "pause" }.into(),
            limiting_resource: if model { "none" } else { "model" }.into(),
            reason: "reasoning waits for the model".into(),
        },
    ]
}

pub fn watch_verdict(can_record: bool, gap: bool) -> &'static str {
    if gap || !can_record {
        "Unknown"
    } else {
        "Watching"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f18_optional_views_pause_and_auth_stays() {
        let high = simulate(8 * 1024 * 1024, 10 * 1024 * 1024 * 1024, true);
        assert!(high.iter().all(|duty| duty.decision == "keep"));
        let low = simulate(8 * 1024 * 1024, 1024, true);
        assert_eq!(
            low.iter().find(|d| d.duty_id == "auth").unwrap().decision,
            "keep"
        );
        assert_eq!(
            low.iter()
                .find(|d| d.duty_id == "preview")
                .unwrap()
                .decision,
            "pause"
        );
        let nomodel = simulate(8 * 1024 * 1024, 10 * 1024 * 1024 * 1024, false);
        assert_eq!(
            nomodel
                .iter()
                .find(|d| d.duty_id == "reason")
                .unwrap()
                .decision,
            "pause"
        );
        assert_eq!(watch_verdict(false, false), "Unknown");
        let recovered = simulate(8 * 1024 * 1024, 10 * 1024 * 1024 * 1024, true);
        assert_eq!(
            recovered
                .iter()
                .find(|d| d.duty_id == "watch")
                .unwrap()
                .decision,
            "keep"
        );
        assert_eq!(watch_verdict(true, true), "Unknown");
    }
}
