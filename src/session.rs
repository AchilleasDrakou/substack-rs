//! The signed-in session used for calls that need an account.

use std::fmt;

/// Name of the cookie Substack sets when you sign in on the web.
pub const DEFAULT_COOKIE_NAME: &str = "substack.sid";

/// A Substack session cookie.
///
/// The value is a secret: anyone holding it can act as your account. This type
/// never prints it. `Debug` shows `Session { name: "substack.sid", value: <redacted> }`.
#[derive(Clone, PartialEq, Eq)]
pub struct Session {
    name: String,
    value: String,
}

impl Session {
    /// A session from the cookie's value, sent as `substack.sid`.
    ///
    /// A value written as `name=value` (for example copied straight from a
    /// `Cookie` header) is split, and that name is used instead.
    pub fn new(value: impl Into<String>) -> Self {
        let raw = value.into();
        let raw = raw.trim();
        match raw.split_once('=') {
            Some((name, value)) if is_cookie_name(name) && !value.is_empty() => Session {
                name: name.to_owned(),
                value: value.to_owned(),
            },
            _ => Session {
                name: DEFAULT_COOKIE_NAME.to_owned(),
                value: raw.to_owned(),
            },
        }
    }

    /// A session sent under a cookie name of your choice, for accounts that
    /// still use an older cookie name such as `connect.sid`.
    pub fn with_cookie_name(name: impl Into<String>, value: impl Into<String>) -> Self {
        Session {
            name: name.into(),
            value: value.into(),
        }
    }

    /// The cookie name this session is sent as.
    pub fn cookie_name(&self) -> &str {
        &self.name
    }

    pub(crate) fn header_value(&self) -> String {
        format!("{}={}", self.name, self.value)
    }
}

fn is_cookie_name(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session")
            .field("name", &self.name)
            .field("value", &format_args!("<redacted>"))
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_never_shows_the_value() {
        let s = Session::new("dummy-secret-value.signature");
        let shown = format!("{s:?}");
        assert!(!shown.contains("secret"), "{shown}");
        assert!(shown.contains("<redacted>"));
    }

    #[test]
    fn plain_value_uses_default_name() {
        let s = Session::new("  test-value-123  ");
        assert_eq!(s.cookie_name(), DEFAULT_COOKIE_NAME);
        assert_eq!(s.header_value(), "substack.sid=test-value-123");
    }

    #[test]
    fn name_value_pair_is_split() {
        let s = Session::new("connect.sid=dummy-value");
        assert_eq!(s.cookie_name(), "connect.sid");
        assert_eq!(s.header_value(), "connect.sid=dummy-value");
    }

    #[test]
    fn value_containing_equals_after_encoded_text_stays_whole() {
        // Base64 padding at the end must not be mistaken for a name.
        let s = Session::new("dummy%3Aab/cd+ef==");
        assert_eq!(s.cookie_name(), DEFAULT_COOKIE_NAME);
        assert_eq!(s.header_value(), "substack.sid=dummy%3Aab/cd+ef==");
    }
}
