//! Label matchers (`name = value`, `name != value`) and label value quoting.

use std::error::Error;
use std::fmt::{self, Write};
use std::str::FromStr;

use serde::Deserialize;
use valycheck_core::{Labels, is_label_name};

/// How a [`Matcher`] compares a label with its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MatchOp {
    /// `=`: the label equals the value.
    Equal,
    /// `!=`: the label differs from the value.
    NotEqual,
}

/// One condition on an alert's labels, `name = value` or `name != value`.
///
/// As in Alertmanager, a missing label counts as the empty string. `Display`
/// always quotes the value, and parsing it gives the same matcher back.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(try_from = "String")]
pub struct Matcher {
    name: String,
    op: MatchOp,
    value: String,
}

/// A label name that is not ASCII letters, digits and `_`, or starts with a digit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelNameError(pub(crate) String);

impl fmt::Display for LabelNameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "`{}` is not a valid label name", self.0)
    }
}

impl Error for LabelNameError {}

/// Why a matcher's text did not parse.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum MatcherError {
    /// No `=` or `!=` operator: the text, as given.
    MissingOperator(String),
    /// A regular expression operator (`=~`, `!~`), unsupported: the text, as given.
    Regex(String),
    /// The name before the operator is not a label name.
    LabelName {
        /// The text, as given.
        input: String,
        /// Why the name was rejected.
        error: LabelNameError,
    },
}

impl fmt::Display for MatcherError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingOperator(input) => {
                write!(f, "invalid matcher `{input}`: expected `name = value` or `name != value`")
            }
            Self::Regex(input) => write!(
                f,
                "invalid matcher `{input}`: regular expressions (=~, !~) are not supported"
            ),
            // Part of the message, not a `source`, so a chain printer shows it once.
            Self::LabelName { input, error } => write!(f, "invalid matcher `{input}`: {error}"),
        }
    }
}

impl Error for MatcherError {}

impl Matcher {
    /// The condition that label `name` compares with `value` by `op`.
    /// # Errors
    /// When `name` is not a valid label name.
    pub fn new(
        name: impl Into<String>,
        op: MatchOp,
        value: impl Into<String>,
    ) -> Result<Self, LabelNameError> {
        let name = name.into();
        if !is_label_name(&name) {
            return Err(LabelNameError(name));
        }
        Ok(Self { name, op, value: value.into() })
    }

    /// The label name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The comparison.
    #[must_use]
    pub const fn op(&self) -> MatchOp {
        self.op
    }

    /// The value compared with.
    #[must_use]
    pub fn value(&self) -> &str {
        &self.value
    }

    /// Whether `labels` satisfy this condition.
    #[must_use]
    pub fn matches(&self, labels: &Labels) -> bool {
        let actual = labels.get(&self.name).map_or("", String::as_str);
        match self.op {
            MatchOp::Equal => actual == self.value,
            MatchOp::NotEqual => actual != self.value,
        }
    }
}

impl fmt::Display for Matcher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let op = match self.op {
            MatchOp::Equal => "=",
            MatchOp::NotEqual => "!=",
        };
        write!(f, "{}{op}", self.name)?;
        write_quoted(f, &self.value)
    }
}

impl FromStr for Matcher {
    type Err = MatcherError;

    /// The operator is the first `=`, `!` or `~`, which no label name holds.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let expected = || MatcherError::MissingOperator(s.to_owned());
        let at = s.find(['=', '!', '~']).ok_or_else(expected)?;
        let (name, rest) = s.split_at_checked(at).ok_or_else(expected)?;
        let (op, value) = if rest.starts_with("=~") || rest.starts_with("!~") {
            return Err(MatcherError::Regex(s.to_owned()));
        } else if let Some(value) = rest.strip_prefix("!=") {
            (MatchOp::NotEqual, value)
        } else if let Some(value) = rest.strip_prefix('=') {
            (MatchOp::Equal, value)
        } else {
            return Err(expected());
        };
        let value = value.trim();
        let value = match value.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
            Some(quoted) => unescape(quoted),
            None => value.to_owned(),
        };
        Self::new(name.trim(), op, value)
            .map_err(|error| MatcherError::LabelName { input: s.to_owned(), error })
    }
}

/// Writes `value` quoted and escaped. Unlike `{:?}`, it does not change with the
/// toolchain's Unicode tables, so it may be stored; [`unescape`] reads it back.
pub(crate) fn write_quoted(out: &mut impl Write, value: &str) -> fmt::Result {
    out.write_char('"')?;
    for c in value.chars() {
        match c {
            '"' => out.write_str("\\\"")?,
            '\\' => out.write_str("\\\\")?,
            '\n' => out.write_str("\\n")?,
            '\r' => out.write_str("\\r")?,
            '\t' => out.write_str("\\t")?,
            c if c.is_control() => write!(out, "\\u{{{:x}}}", u32::from(c))?,
            c => out.write_char(c)?,
        }
    }
    out.write_char('"')
}

/// The text between the quotes, unescaped; `\0` and `\'` too, so a value an older
/// build wrote with `{:?}` reads back. Other backslashes are kept as written.
fn unescape(quoted: &str) -> String {
    let mut out = String::with_capacity(quoted.len());
    let mut chars = quoted.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('0') => out.push('\0'),
            Some(c @ ('"' | '\\' | '\'')) => out.push(c),
            Some('u') => match unicode_escape(chars.as_str()) {
                Some((c, after)) => {
                    out.push(c);
                    chars = after.chars();
                }
                None => out.push_str("\\u"),
            },
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

fn unicode_escape(rest: &str) -> Option<(char, &str)> {
    let (hex, after) = rest.strip_prefix('{')?.split_once('}')?;
    let c = u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)?;
    Some((c, after))
}

impl TryFrom<String> for Matcher {
    type Error = MatcherError;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        s.parse()
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::test_support::labels;

    #[test]
    fn matchers_parse() {
        let m: Matcher = "env=prod".parse().unwrap();
        assert_eq!(m, Matcher::new("env", MatchOp::Equal, "prod").unwrap());
        let m: Matcher = r#" team != "core team" "#.parse().unwrap();
        assert_eq!(m, Matcher::new("team", MatchOp::NotEqual, "core team").unwrap());
        assert_eq!(m.to_string(), r#"team!="core team""#);
        let m: Matcher = "env = \"\"".parse().unwrap();
        assert!(m.matches(&labels(&[])));
        assert!(!m.matches(&labels(&[("env", "x")])));
        for (bad, needle) in [
            ("env=~prod", "regular expressions"),
            ("env", "expected"),
            ("= prod", "not a valid label name"),
            ("1env = x", "not a valid label name"),
            ("my-env = x", "not a valid label name"),
        ] {
            let err = bad.parse::<Matcher>().unwrap_err().to_string();
            assert!(err.contains(needle), "{bad}: {err}");
        }
        let input = |s: &str| s.to_owned();
        assert_eq!("env=~prod".parse::<Matcher>(), Err(MatcherError::Regex(input("env=~prod"))));
        assert_eq!("env !~ x".parse::<Matcher>(), Err(MatcherError::Regex(input("env !~ x"))));
        assert_eq!("env".parse::<Matcher>(), Err(MatcherError::MissingOperator(input("env"))));
        assert_eq!(
            "env ! x".parse::<Matcher>(),
            Err(MatcherError::MissingOperator(input("env ! x")))
        );
        assert_eq!(
            "my-env = x".parse::<Matcher>(),
            Err(MatcherError::LabelName {
                input: input("my-env = x"),
                error: LabelNameError("my-env".to_owned()),
            })
        );
        assert_eq!(
            Matcher::new("my-env", MatchOp::Equal, "x").unwrap_err().to_string(),
            "`my-env` is not a valid label name"
        );
    }

    #[test]
    fn a_quoted_value_may_hold_operators_quotes_and_backslashes() {
        for (text, op, value) in [
            (r#"q = "a!=b""#, MatchOp::Equal, "a!=b"),
            (r#"q != "a=~b!~c""#, MatchOp::NotEqual, "a=~b!~c"),
            (r#"q = "say \"hi\"""#, MatchOp::Equal, r#"say "hi""#),
            (r#"p = "C:\\x""#, MatchOp::Equal, r"C:\x"),
            (r#"p = "C:\x""#, MatchOp::Equal, r"C:\x"),
            (r#"m = "line\nnext\u{301}""#, MatchOp::Equal, "line\nnext\u{301}"),
            ("q = a!=b", MatchOp::Equal, "a!=b"),
        ] {
            let m: Matcher = text.parse().unwrap();
            assert_eq!((m.op(), m.value()), (op, value), "{text}");
        }
        let m = Matcher::new("team", MatchOp::Equal, "a\"b\\c\u{7}").unwrap();
        assert_eq!(m.to_string(), r#"team="a\"b\\c\u{7}""#);
    }

    fn any_matcher() -> impl Strategy<Value = Matcher> {
        let name = "[A-Za-z_][A-Za-z0-9_]{0,8}";
        let op = prop_oneof![Just(MatchOp::Equal), Just(MatchOp::NotEqual)];
        let value = prop::collection::vec(any::<char>(), 0..24).prop_map(String::from_iter);
        (name, op, value).prop_map(|(name, op, value)| Matcher::new(name, op, value).unwrap())
    }

    proptest! {
        #[test]
        fn display_and_parse_round_trip(matcher in any_matcher()) {
            prop_assert_eq!(matcher.to_string().parse::<Matcher>(), Ok(matcher));
        }
    }
}
