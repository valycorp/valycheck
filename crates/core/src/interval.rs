use std::{fmt, str::FromStr, time::Duration};

use jiff::SignedDuration;
use serde::{Deserialize, Serialize};

use crate::ParseError;

const EXPECTED: &str =
    "expected a positive duration such as \"30s\", \"500ms\", \"4h\" or \"1h30m\"";

/// A positive length of time, written as text such as `"30s"` or `"1h30m"`.
///
/// Every duration in a monitor (its interval, a request timeout, a push grace
/// period, a response-time limit) is an `Interval`, so they all parse one way:
/// jiff's friendly duration format (`"30s"`, `"500ms"`, `"1h 30m"`,
/// `"2 hours"`) or ISO 8601 (`"PT30S"`). Zero and negative durations are
/// rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Interval(Duration);

impl Interval {
    /// Wraps `duration`, or `None` when it is zero or too long to print
    /// (more than `i64::MAX` seconds).
    #[must_use = "the interval is lost if dropped; `None` means the duration was zero or too long"]
    pub fn new(duration: Duration) -> Option<Self> {
        let printable = SignedDuration::try_from(duration).is_ok();
        (printable && !duration.is_zero()).then_some(Self(duration))
    }

    /// A whole number of seconds, from 1 to `i64::MAX` (the longest
    /// interval that prints).
    ///
    /// # Panics
    ///
    /// `secs` is zero or over `i64::MAX`. It is a `const fn` for literals,
    /// so in a `const` such as [`crate::DEFAULT_TIMEOUT`] a wrong value is a
    /// compile error, not a panic at run time.
    pub(crate) const fn from_secs(secs: u64) -> Self {
        assert!(secs != 0, "an Interval must not be zero");
        assert!(secs <= i64::MAX.unsigned_abs(), "an Interval must be at most i64::MAX seconds");
        Self(Duration::from_secs(secs))
    }

    /// The length of time as a [`Duration`].
    #[must_use = "converting the interval does not change it"]
    pub const fn as_duration(self) -> Duration {
        self.0
    }
}

impl FromStr for Interval {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let err = |reason: String| ParseError::new("duration", s, reason);
        let signed: SignedDuration = s.parse().map_err(|e| err(format!("{EXPECTED} ({e})")))?;
        if !signed.is_positive() {
            return Err(err(format!("{EXPECTED}; it must be greater than zero")));
        }
        let duration = Duration::try_from(signed).map_err(|e| err(e.to_string()))?;
        Ok(Self(duration))
    }
}

crate::parse::serde_via_string!(Interval);

impl fmt::Display for Interval {
    /// The friendly form, such as `30s` or `1h 30m`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match SignedDuration::try_from(self.0) {
            Ok(signed) => write!(f, "{signed:#}"),
            Err(_) => write!(f, "{}s", self.0.as_secs()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(n: u64) -> Interval {
        Interval(Duration::from_secs(n))
    }

    #[test]
    fn parses_friendly_and_iso_durations() {
        assert_eq!("30s".parse::<Interval>(), Ok(secs(30)));
        assert_eq!("4h".parse::<Interval>(), Ok(secs(4 * 3600)));
        assert_eq!("1h30m".parse::<Interval>(), Ok(secs(5400)));
        assert_eq!("1h 30m".parse::<Interval>(), Ok(secs(5400)));
        assert_eq!("2 minutes".parse::<Interval>(), Ok(secs(120)));
        assert_eq!("PT30S".parse::<Interval>(), Ok(secs(30)));
        assert_eq!(
            "500ms".parse::<Interval>().map(Interval::as_duration),
            Ok(Duration::from_millis(500))
        );
    }

    #[test]
    fn rejects_invalid_input() {
        for input in ["", "30", "s", "abc", "30 parsecs", "-30s", "0s", "0", "1.5.3s"] {
            let err = input.parse::<Interval>().expect_err(input);
            let msg = err.to_string();
            assert!(msg.starts_with(&format!("invalid duration `{input}`")), "{msg}");
            assert!(msg.contains("\"30s\""), "{msg}");
        }
    }

    #[test]
    fn displays_in_friendly_form_and_round_trips() {
        for input in ["30s", "4h", "1h 30m", "500ms"] {
            let interval: Interval = input.parse().unwrap();
            assert_eq!(interval.to_string(), input);
            assert_eq!(interval.to_string().parse::<Interval>(), Ok(interval));
        }
    }

    #[test]
    fn from_secs_keeps_the_interval_rules() {
        assert_eq!(Interval::from_secs(1), secs(1));
        let longest = Interval::from_secs(i64::MAX.unsigned_abs());
        assert_eq!(Interval::new(longest.as_duration()), Some(longest));
        assert!(std::panic::catch_unwind(|| Interval::from_secs(0)).is_err());
        assert!(std::panic::catch_unwind(|| Interval::from_secs(u64::MAX)).is_err());
    }

    #[test]
    fn new_rejects_zero() {
        assert_eq!(Interval::new(Duration::ZERO), None);
        assert_eq!(Interval::new(Duration::from_secs(5)), Some(secs(5)));
        assert_eq!(Interval::new(Duration::MAX), None);
    }
}
