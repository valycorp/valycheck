use std::fmt;

/// Text that does not parse into one of the core value types.
///
/// The message names what was being parsed, repeats the input and says what
/// was expected, so a config error points at the fix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    what: &'static str,
    input: String,
    reason: String,
}

impl ParseError {
    pub(crate) fn new(what: &'static str, input: &str, reason: impl Into<String>) -> Self {
        Self { what, input: input.to_owned(), reason: reason.into() }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid {} `{}`: {}", self.what, self.input, self.reason)
    }
}

impl std::error::Error for ParseError {}

/// Implements, for each type, the `TryFrom<String>` and `From<T> for String`
/// pair that `#[serde(try_from = "String", into = "String")]` needs, through
/// the type's `FromStr` (with [`ParseError`] as its error) and `Display`.
macro_rules! serde_via_string {
    ($($ty:ty),+ $(,)?) => {$(
        impl TryFrom<String> for $ty {
            type Error = $crate::ParseError;

            fn try_from(s: String) -> Result<Self, Self::Error> {
                s.parse()
            }
        }

        impl From<$ty> for String {
            fn from(value: $ty) -> Self {
                value.to_string()
            }
        }
    )+};
}

pub(crate) use serde_via_string;
