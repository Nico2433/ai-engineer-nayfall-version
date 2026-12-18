//! `Secret`: a credential (an API key, the RCON password, a token) that cannot be printed by accident. `Debug` and
//! `Display` show a placeholder, so `{:?}` of any struct holding one, a log line or a panic message never carries the
//! value; reading it takes an explicit `expose()`. The bytes are overwritten when the value is dropped.
//! `redact_secrets` is the matching scrub for free text that may hold a token (log lines, error bodies).
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(String);

pub const PLACEHOLDER: &str = "<secret>";

impl Secret {
    pub fn new(value: impl Into<String>) -> Secret {
        Secret(value.into())
    }

    /// The value itself: the one way to get at it (a header, a socket, the credential store).
    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Read-only access as `&str` (`opt.as_deref()`, `len()`): reading is deliberate, printing is what is redacted.
impl std::ops::Deref for Secret {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(PLACEHOLDER)
    }
}

impl std::fmt::Display for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(PLACEHOLDER)
    }
}

impl From<String> for Secret {
    fn from(v: String) -> Secret {
        Secret(v)
    }
}

impl From<&str> for Secret {
    fn from(v: &str) -> Secret {
        Secret(v.to_string())
    }
}

impl PartialEq<str> for Secret {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl PartialEq<&str> for Secret {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        // SAFETY: zeroing initialized bytes of the string's own buffer keeps it valid UTF-8 (NUL is ASCII). Volatile so the
        // compiler cannot drop the writes as dead stores.
        unsafe {
            for b in self.0.as_bytes_mut() {
                std::ptr::write_volatile(b, 0);
            }
        }
    }
}

static BEARER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)Bearer\s+\S+").unwrap());
static KEYED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?-u:\b)(sk|ghp|gho|xox[a-z])[-_][A-Za-z0-9_-]{8,}").unwrap());

/// `text` without bearer values and well-known key shapes (`sk-…`, `ghp_…`, `xox…-…`).
pub fn redact_secrets(text: &str) -> String {
    let t = BEARER.replace_all(text, "Bearer …");
    KEYED.replace_all(&t, "…").into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_nothing_but_exposes_on_request() {
        let s = Secret::new("sk-ant-canary-123456");
        assert_eq!(format!("{s:?}{s}"), "<secret><secret>");
        assert_eq!(s.expose(), "sk-ant-canary-123456");
        assert!(!format!("{:?}", Some(s.clone())).contains("canary"));
        assert_eq!(
            serde_json::to_string(&s).unwrap(),
            "\"sk-ant-canary-123456\""
        );
        assert_eq!(serde_json::from_str::<Secret>("\"k\"").unwrap(), "k");
    }

    #[test]
    fn scrubs_bearer_and_key_shapes() {
        let t = redact_secrets("Authorization: Bearer abc.def and sk-ant-api03-ABCDEFGH12 here");
        assert!(!t.contains("abc.def") && !t.contains("ABCDEFGH12"), "{t}");
    }
}
