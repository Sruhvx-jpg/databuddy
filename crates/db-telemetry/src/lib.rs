#![forbid(unsafe_code)]

use std::fmt;

/// Canonical header used for end-to-end request correlation across web, agent, and API.
pub const REQUEST_ID_HEADER: &str = "x-request-id";

/// Log output format selected by environment (`pretty` in dev, `json` in prod).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFormat {
    Pretty,
    Json,
}

/// Wrapper that guarantees sensitive values are never printed in `Debug` or `Display` logs.
#[derive(Clone, PartialEq, Eq)]
pub struct Redacted<T>(T);

impl<T> Redacted<T> {
    #[must_use]
    pub fn new(inner: T) -> Self {
        Self(inner)
    }

    #[must_use]
    pub fn expose(&self) -> &T {
        &self.0
    }
}

impl<T> fmt::Debug for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl<T> fmt::Display for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacted_never_leaks_secret_in_debug_or_display() {
        let secret = Redacted::new("super-secret-token");
        assert_eq!(format!("{secret:?}"), "[REDACTED]");
        assert_eq!(format!("{secret}"), "[REDACTED]");
        assert_eq!(secret.expose(), &"super-secret-token");
    }
}
