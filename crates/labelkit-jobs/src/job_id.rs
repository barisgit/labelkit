//! Stable print-intent identifiers.

use std::fmt;

use labelkit::{Error, ErrorCode, Result};
use serde::Serialize;

/// One physical-print intent. Reused across retries; a new intent needs a new id.
///
/// 1-128 ASCII letters, digits, `.`, `_`, `:` or `-`, starting with a letter or digit.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct JobId(String);

impl JobId {
    /// Validate a job id.
    pub fn new(id: &str) -> Result<Self> {
        let valid = (1..=128).contains(&id.len())
            && id.starts_with(|c: char| c.is_ascii_alphanumeric())
            && id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '-'));
        if valid {
            Ok(Self(id.to_owned()))
        } else {
            Err(Error::new(
                ErrorCode::InvalidJobId,
                format!("Invalid job id {id:?}."),
            ))
        }
    }

    /// The id as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for JobId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_the_documented_alphabet_only() {
        for good in ["a", "inventory-12-v1", "lot:42.b_7", &"x".repeat(128)] {
            assert!(JobId::new(good).is_ok(), "{good}");
        }
        for bad in ["", "-a", ".a", "a b", "a/b", "č", &"x".repeat(129)] {
            assert_eq!(
                JobId::new(bad).unwrap_err().code,
                ErrorCode::InvalidJobId,
                "{bad}"
            );
        }
    }
}
