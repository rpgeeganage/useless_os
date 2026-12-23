use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Receipt {
    pub peer_id: String,
    pub batch_ref: String,
    pub request_id: String,
    pub verdict: String,
    pub window: String,
    pub evidence: String,
}

#[derive(Debug, Clone)]
pub struct FakePeer {
    pub peer_id: String,
    pub online: bool,
    pub batches: Vec<(String, String, u64)>,
}

pub fn query(
    peer: &FakePeer,
    expected_peer: &str,
    batch_ref: &str,
    request_id: &str,
    now: u64,
    expiry: u64,
    complete: bool,
) -> Receipt {
    if peer.peer_id != expected_peer || now > expiry || !peer.online {
        return unknown(expected_peer, batch_ref, request_id);
    }
    if let Some((_, verdict, seen)) = peer.batches.iter().find(|(batch, _, _)| batch == batch_ref) {
        if now.saturating_sub(*seen) > 30 {
            return unknown(expected_peer, batch_ref, request_id);
        }
        return Receipt {
            peer_id: expected_peer.into(),
            batch_ref: batch_ref.into(),
            request_id: request_id.into(),
            verdict: verdict.clone(),
            window: "0-30".into(),
            evidence: format!("ref:{request_id}"),
        };
    }
    if complete {
        Receipt {
            peer_id: expected_peer.into(),
            batch_ref: batch_ref.into(),
            request_id: request_id.into(),
            verdict: "absent".into(),
            window: "0-30".into(),
            evidence: format!("ref:{request_id}"),
        }
    } else {
        unknown(expected_peer, batch_ref, request_id)
    }
}

pub fn combine(local_verified: bool, remote: &Receipt) -> (String, String, bool) {
    let local = if local_verified {
        "verified"
    } else {
        "unverified"
    };
    let dispute = local_verified && remote.verdict == "absent";
    (local.into(), remote.verdict.clone(), dispute)
}

fn unknown(peer: &str, batch: &str, request_id: &str) -> Receipt {
    Receipt {
        peer_id: peer.into(),
        batch_ref: batch.into(),
        request_id: request_id.into(),
        verdict: "unknown".into(),
        window: "unknown".into(),
        evidence: format!("ref:{request_id}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f04_fake_peers_and_no_file_leak() {
        let peer = FakePeer {
            peer_id: "archive".into(),
            online: true,
            batches: vec![("batch-a".into(), "received".into(), 10)],
        };
        let received = query(&peer, "archive", "batch-a", "r1", 12, 40, true);
        assert_eq!(received.verdict, "received");
        let absent = query(&peer, "archive", "batch-b", "r2", 12, 40, true);
        assert_eq!(absent.verdict, "absent");
        let stale = query(&peer, "archive", "batch-a", "r3", 50, 80, true);
        assert_eq!(stale.verdict, "unknown");
        let wrong = query(&peer, "other", "batch-a", "r4", 12, 40, true);
        assert_eq!(wrong.verdict, "unknown");
        let mut offline = peer.clone();
        offline.online = false;
        let off = query(&offline, "archive", "batch-a", "r5", 12, 40, true);
        assert_eq!(off.verdict, "unknown");
        let blob = serde_json::to_string(&received).unwrap();
        assert!(!blob.contains("note.txt"));
        assert!(!blob.contains("SECRET"));
        let other_batch = query(&peer, "archive", "batch-b", "r6", 12, 40, true);
        assert_ne!(other_batch.batch_ref, "batch-a");
        let combined = combine(true, &off);
        assert_eq!(combined.0, "verified");
        assert_eq!(combined.1, "unknown");
    }
}
