use std::{fmt, time::Duration};

use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;

use crate::{Interval, RuleError};

/// A passive check: the service calls the push URL carrying `token`, and the
/// monitor is down when no call arrives within the interval plus `grace`.
///
/// The token is the push URL's only credential, so [`fmt::Debug`] shows it
/// as `***`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PushCheck {
    /// The secret that identifies this monitor in its push URL.
    pub token: String,
    /// Extra time allowed after the interval; none when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grace: Option<Interval>,
}

impl PushCheck {
    /// The shortest token a push check accepts, in characters. The token is
    /// the push URL's only credential, so a short one could be guessed; the
    /// tokens the web UI makes are 64 hex digits.
    pub const MIN_TOKEN_LEN: usize = 16;

    /// The token is at least [`Self::MIN_TOKEN_LEN`] characters long. The
    /// error never shows the token.
    pub(super) fn check_rules(&self) -> Result<(), RuleError> {
        if self.token.chars().count() < Self::MIN_TOKEN_LEN {
            return Err(RuleError::new(format!(
                "push token must be at least {} characters; use a long random one",
                Self::MIN_TOKEN_LEN
            )));
        }
        Ok(())
    }

    /// Whether `token` is this monitor's token.
    ///
    /// Tokens of the same length are compared with `subtle`'s
    /// [`ConstantTimeEq`], which is written so that the time taken does not
    /// depend on where they differ. A length mismatch returns early, and the
    /// length is no secret.
    #[must_use]
    pub fn accepts(&self, token: &str) -> bool {
        self.token.as_bytes().ct_eq(token.as_bytes()).into()
    }

    /// How long the monitor waits for a push before counting a failure: the
    /// monitor's `interval` plus the grace period.
    #[must_use]
    pub fn window(&self, interval: Interval) -> Interval {
        let grace = self.grace.map_or(Duration::ZERO, Interval::as_duration);
        Interval::new(interval.as_duration().saturating_add(grace)).unwrap_or(interval)
    }
}

impl fmt::Debug for PushCheck {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { token: _, grace } = self;
        f.debug_struct("PushCheck").field("token", &"***").field("grace", grace).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Check, Monitor};

    fn push(token: &str, grace: Option<u64>) -> PushCheck {
        PushCheck { token: token.to_owned(), grace: grace.map(Interval::from_secs) }
    }

    #[test]
    fn accepts_only_the_exact_token() {
        let check = push("s3cret-token", None);
        assert!(check.accepts("s3cret-token"));
        assert!(!check.accepts("s3cret-tokem"));
        assert!(!check.accepts("x3cret-token"));
        assert!(!check.accepts("s3cret"));
        assert!(!check.accepts("s3cret-token-and-more"));
        assert!(!check.accepts(""));
    }

    #[test]
    fn window_is_the_interval_plus_the_grace() {
        let interval = Interval::from_secs(30);
        assert_eq!(push("t", None).window(interval), interval);
        assert_eq!(push("t", Some(10)).window(interval), Interval::from_secs(40));
    }

    #[test]
    fn check_rules_reject_a_short_token_without_showing_it() {
        for weak in ["", "s3cret", "s3cret-01234567"] {
            let err = push(weak, None).check_rules().unwrap_err().to_string();
            assert!(err.contains("at least 16 characters"), "{err}");
            assert!(weak.is_empty() || !err.contains(weak), "{err}");
        }
        assert_eq!(push("s3cret-012345678", None).check_rules(), Ok(()));
        let monitor = toml::from_str::<Monitor>(
            "name = \"cron\"\ninterval = \"1h\"\ncheck = { push = { token = \"short\" } }",
        );
        let err = monitor.unwrap_err().to_string();
        assert!(err.contains("monitor `cron`: push token must be at least"), "{err}");
    }

    #[test]
    fn debug_never_shows_the_token() {
        let check = push("s3cret-token", Some(5));
        let monitor: Monitor = toml::from_str(
            "name = \"cron\"\ninterval = \"1h\"\ncheck = { push = { token = \"s3cret-token-0123456789\" } }",
        )
        .unwrap();
        for shown in
            [format!("{check:?}"), format!("{:?}", Check::Push(check)), format!("{monitor:?}")]
        {
            assert!(!shown.contains("s3cret"), "{shown}");
            assert!(shown.contains(r#"token: "***""#), "{shown}");
        }
    }
}
