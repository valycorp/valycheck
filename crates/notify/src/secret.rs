//! Secrets in the configuration, such as passwords.

use std::fmt;

use serde::Deserialize;
use zeroize::{Zeroize, ZeroizeOnDrop};

/// A secret string, such as a password.
///
/// `Debug` prints `<redacted>`, so a configuration holding one can still
/// derive `Debug`; the value is read only through [`Secret::expose`]. The
/// buffer is wiped when the secret is dropped, so a reloaded or freed
/// configuration leaves no password behind in freed memory.
///
/// The wipe is derived: `ZeroizeOnDrop` generates the `Drop` impl that
/// zeroizes the string, so the marker and the wipe cannot drift apart, and
/// `Zeroize` wipes the string the same way on demand.
#[derive(Clone, PartialEq, Eq, Deserialize, Zeroize, ZeroizeOnDrop)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    /// Wraps `value`.
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The secret itself, to hand to whatever needs it.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

impl From<String> for Secret {
    fn from(value: String) -> Self {
        Self(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zeroize_wipes_the_secret() {
        // The marker comes only from the derive, which also generates the
        // `Drop` that wipes the string as `zeroize` does here.
        fn zeroizes_on_drop<T: ZeroizeOnDrop>() {}
        zeroizes_on_drop::<Secret>();
        let mut secret = Secret::new("hunter2");
        secret.zeroize();
        assert_eq!(secret.expose(), "");
    }

    #[test]
    fn debug_is_redacted() {
        assert_eq!(format!("{:?}", Secret::new("hunter2")), "<redacted>");
    }
}
