use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Answer {
    pub verdict: String,
    pub window: String,
    pub reference: String,
}

pub fn disclose(
    granted: bool,
    revoked: bool,
    expired: bool,
    complete: bool,
    used: u32,
    max_uses: u32,
    disconnect_before_failure: bool,
) -> Result<Answer, String> {
    if !granted || revoked || expired || used >= max_uses {
        return Err("denied".into());
    }
    if !complete {
        return Ok(Answer {
            verdict: "unknown".into(),
            window: "unknown".into(),
            reference: "ref-1".into(),
        });
    }
    Ok(Answer {
        verdict: if disconnect_before_failure {
            "yes"
        } else {
            "no"
        }
        .into(),
        window: "t0-t1".into(),
        reference: "ref-1".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f24_grant_revoke_and_no_leak() {
        let yes = disclose(true, false, false, true, 0, 1, true).unwrap();
        assert_eq!(yes.verdict, "yes");
        let blob = serde_json::to_string(&yes).unwrap();
        assert!(!blob.contains("/Users"));
        assert!(!blob.contains("hostname"));
        assert!(disclose(false, false, false, true, 0, 1, true).is_err());
        assert!(disclose(true, true, false, true, 0, 1, true).is_err());
        assert!(disclose(true, false, true, true, 0, 1, true).is_err());
        assert_eq!(
            disclose(true, false, false, false, 0, 1, true)
                .unwrap()
                .verdict,
            "unknown"
        );
        assert!(disclose(true, false, false, true, 1, 1, true).is_err());
    }
}
