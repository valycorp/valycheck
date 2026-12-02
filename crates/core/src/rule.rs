use std::fmt;

/// A rule a monitor's configuration breaks beyond what its types carry, such
/// as `interval 500ms is below the minimum of 1s`.
///
/// It displays as a lower-case phrase with no full stop, so a caller can say
/// which monitor it applies to or turn it into a sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleError(String);

impl RuleError {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for RuleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for RuleError {}
