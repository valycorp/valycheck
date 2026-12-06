use std::{fmt, time::Duration};

use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;

use crate::{Interval, RuleError};

/// A passive check: the service calls the push URL carrying `token`, and the
/// monitor is down when no call arrives within the interval plus `grace`.
///
/// The token is the push URL's only credential, so [`fmt::Debug`] shows it
/// as `***`. It is set only through [`PushCheck::new`], deserializing
/// included, so it is always at least [`PushCheck::MIN_TOKEN_LEN`]
/// characters.
///
/// [`Serialize`] writes the token in clear: that is the form the store keeps, and
/// it is the one use a check's serialization is for (see the decision on
/// [`redact_url`](crate::redact_url)).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "PushDef", into = "PushDef")]
pub struct PushCheck {
    token: String,
    /// Extra time allowed after the interval; none when left out.
    pub grace: Option<Interval>,
}

impl PushCheck {
    /// The shortest token a push check accepts, in characters. The token is
    /// the push URL's only credential, so a short one could be guessed; the
    /// tokens the web UI makes are 64 hex digits.
    pub const MIN_TOKEN_LEN: usize = 16;

    /// A push check identified by `token`, with no grace period.
    ///
    /// # Errors
    ///
    /// `token` is shorter than [`Self::MIN_TOKEN_LEN`] characters. The error
    /// never shows the token.
    pub fn new(token: String) -> Result<Self, RuleError> {
        if token.chars().count() < Self::MIN_TOKEN_LEN {
            return Err(RuleError::new(format!(
                "push token must be at least {} characters; use a long random one",
                Self::MIN_TOKEN_LEN
            )));
        }
        Ok(Self { token, grace: None })
    }

    /// The secret that identifies this monitor in its push URL.
    #[must_use = "reading the token has no effect on its own"]
    pub fn token(&self) -> &str {
        &self.token
    }

    /// Whether `token` is this monitor's token.
    ///
    /// Tokens of the same length are compared with `subtle`'s
    /// [`ConstantTimeEq`], which is written so that the time taken does not
    /// depend on where they differ. A length mismatch returns early, and the
    /// length is no secret.
    #[must_use = "a push whose token is never compared is never refused"]
    pub fn accepts(&self, token: &str) -> bool {
        self.token.as_bytes().ct_eq(token.as_bytes()).into()
    }

    /// How long the monitor waits for a push before counting a failure: the
    /// monitor's `interval` plus the grace period.
    #[must_use = "the widened window is returned; the check is not changed"]
    pub fn window(&self, interval: Interval) -> Interval {
        let grace = self.grace.map_or(Duration::ZERO, Interval::as_duration);
        Interval::new(interval.as_duration().saturating_add(grace)).unwrap_or(interval)
    }
}

/// A push check as written.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PushDef {
    token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    grace: Option<Interval>,
}

impl TryFrom<PushDef> for PushCheck {
    type Error = RuleError;

    fn try_from(def: PushDef) -> Result<Self, Self::Error> {
        let PushDef { token, grace } = def;
        Ok(Self { grace, ..Self::new(token)? })
    }
}

impl From<PushCheck> for PushDef {
    fn from(check: PushCheck) -> Self {
        let PushCheck { token, grace } = check;
        Self { token, grace }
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

    const TOKEN: &str = "s3cret-token-0123";

    fn push(token: &str, grace: Option<u64>) -> PushCheck {
        PushCheck {
            grace: grace.map(Interval::from_secs),
            ..PushCheck::new(token.to_owned()).unwrap()
        }
    }

    #[test]
    fn accepts_only_the_exact_token() {
        let check = push(TOKEN, None);
        assert!(check.accepts(TOKEN));
        assert!(!check.accepts("s3cret-token-0124"));
        assert!(!check.accepts("x3cret-token-0123"));
        assert!(!check.accepts("s3cret"));
        assert!(!check.accepts("s3cret-token-0123-and-more"));
        assert!(!check.accepts(""));
    }

    #[test]
    fn window_is_the_interval_plus_the_grace() {
        let interval = Interval::from_secs(30);
        assert_eq!(push(TOKEN, None).window(interval), interval);
        assert_eq!(push(TOKEN, Some(10)).window(interval), Interval::from_secs(40));
    }

    #[test]
    fn a_short_token_is_refused_without_being_shown() {
        for weak in ["", "s3cret", "s3cret-01234567"] {
            let err = PushCheck::new(weak.to_owned()).unwrap_err().to_string();
            assert!(err.contains("at least 16 characters"), "{err}");
            assert!(weak.is_empty() || !err.contains(weak), "{err}");
            let text = format!(r#"push = {{ token = "{weak}" }}"#);
            let err = crate::check::refused_check(&text);
            assert!(err.contains("at least 16 characters"), "{err}");
            assert!(weak.is_empty() || !err.contains(weak), "{err}");
        }
        assert_eq!(
            PushCheck::new("s3cret-012345678".to_owned()).unwrap().token(),
            "s3cret-012345678"
        );
        let monitor = toml::from_str::<Monitor>(
            "name = \"cron\"\ninterval = \"1h\"\ncheck = { push = { token = \"short\" } }",
        );
        let err = monitor.unwrap_err().message().to_owned();
        assert!(err.starts_with("push token must be at least"), "{err}");
    }

    #[test]
    fn debug_never_shows_the_token() {
        let check = push(TOKEN, Some(5));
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
