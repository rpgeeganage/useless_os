use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Compatibility {
    pub package_version: String,
    pub missing_capabilities: Vec<String>,
    pub positive_test: String,
    pub refusal_test: String,
    pub compatible: bool,
}

pub fn assess(
    version: &str,
    has_media: bool,
    example_ok: bool,
    refusal_ok: bool,
) -> Compatibility {
    let mut missing = Vec::new();
    if !has_media {
        missing.push("media".into());
    }
    Compatibility {
        package_version: version.into(),
        missing_capabilities: missing.clone(),
        positive_test: if example_ok { "pass" } else { "fail" }.into(),
        refusal_test: if refusal_ok { "pass" } else { "fail" }.into(),
        compatible: missing.is_empty() && example_ok && refusal_ok,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f22_incompatible_when_media_or_tests_fail() {
        assert!(assess("1", true, true, true).compatible);
        assert!(!assess("1", false, true, true).compatible);
        assert!(!assess("1", true, false, true).compatible);
        assert!(!assess("1", true, true, false).compatible);
    }
}
