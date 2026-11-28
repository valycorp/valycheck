use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};

use crate::{Interval, ParseError};

/// One condition an HTTP response must meet for the check to be up.
///
/// In TOML each assertion is a table with one key naming its kind:
/// `{ status = "2xx" }`, `{ body_contains = "ok" }`,
/// `{ json_pointer = { pointer = "/status", value = "ok" } }`,
/// `{ response_time = { max = "500ms" } }`,
/// `{ cert_expires_after = { days = 14 } }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Assertion {
    /// The status code is in this range.
    Status(StatusRange),
    /// The body contains this text.
    BodyContains(String),
    /// The body does not contain this text.
    BodyNotContains(String),
    /// The JSON body has a value at `pointer` (RFC 6901) that compares to
    /// `value` with `op`.
    JsonPointer {
        /// Where to look, such as `/data/status`.
        pointer: String,
        /// How to compare; equality when left out.
        #[serde(default)]
        op: Cmp,
        /// The value to compare with.
        value: serde_json::Value,
    },
    /// The response arrives within `max`.
    ResponseTime {
        /// The slowest acceptable response.
        max: Interval,
    },
    /// The TLS certificate is valid for at least `days` more days.
    CertExpiresAfter {
        /// The minimum number of days left.
        days: u16,
    },
}

/// A comparison used by [`Assertion::JsonPointer`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cmp {
    /// Equal.
    #[default]
    Eq,
    /// Not equal.
    Ne,
    /// Less than.
    Lt,
    /// Less than or equal.
    Le,
    /// Greater than.
    Gt,
    /// Greater than or equal.
    Ge,
}

/// An inclusive range of HTTP status codes within 100-599.
///
/// Written as a class (`"2xx"`), a single code (`"200"`) or a range
/// (`"200-299"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct StatusRange {
    lo: u16,
    hi: u16,
}

const EXPECTED: &str =
    "expected a class like \"2xx\", a code like \"200\" or a range like \"200-299\"";

/// The status classes and the codes each covers.
const CLASSES: [(&str, u16, u16); 5] =
    [("1xx", 100, 199), ("2xx", 200, 299), ("3xx", 300, 399), ("4xx", 400, 499), ("5xx", 500, 599)];

impl StatusRange {
    /// The lowest code in the range.
    #[must_use]
    pub const fn lo(self) -> u16 {
        self.lo
    }

    /// The highest code in the range.
    #[must_use]
    pub const fn hi(self) -> u16 {
        self.hi
    }

    /// Whether `code` is in the range.
    #[must_use]
    pub const fn contains(self, code: u16) -> bool {
        self.lo <= code && code <= self.hi
    }
}

fn parse_code(input: &str, code: &str) -> Result<u16, ParseError> {
    let err = |reason: String| ParseError::new("status range", input, reason);
    if code.len() != 3 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return Err(err(format!("`{code}` is not a three-digit status code; {EXPECTED}")));
    }
    let n: u16 = code.parse().map_err(|e| err(format!("{e}")))?;
    if (100..=599).contains(&n) {
        Ok(n)
    } else {
        Err(err(format!("status code {n} is outside 100-599")))
    }
}

impl FromStr for StatusRange {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if let Some(&(_, lo, hi)) = CLASSES.iter().find(|(class, ..)| class.eq_ignore_ascii_case(s))
        {
            return Ok(Self { lo, hi });
        }
        let (lo, hi) = if let Some((lo, hi)) = s.split_once('-') {
            (parse_code(s, lo)?, parse_code(s, hi)?)
        } else {
            let code = parse_code(s, s)?;
            (code, code)
        };
        if lo > hi {
            return Err(ParseError::new(
                "status range",
                s,
                format!("the range starts at {lo}, after its end {hi}"),
            ));
        }
        Ok(Self { lo, hi })
    }
}

impl TryFrom<String> for StatusRange {
    type Error = ParseError;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        s.parse()
    }
}

impl fmt::Display for StatusRange {
    /// The shortest form that parses back: `2xx`, `200` or `200-204`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some((class, ..)) =
            CLASSES.iter().find(|&&(_, lo, hi)| (lo, hi) == (self.lo, self.hi))
        {
            f.write_str(class)
        } else if self.lo == self.hi {
            write!(f, "{}", self.lo)
        } else {
            write!(f, "{}-{}", self.lo, self.hi)
        }
    }
}

impl From<StatusRange> for String {
    fn from(range: StatusRange) -> Self {
        range.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(lo: u16, hi: u16) -> StatusRange {
        StatusRange { lo, hi }
    }

    #[test]
    fn parses_classes_codes_and_ranges() {
        assert_eq!("2xx".parse(), Ok(range(200, 299)));
        assert_eq!("5XX".parse(), Ok(range(500, 599)));
        assert_eq!("200".parse(), Ok(range(200, 200)));
        assert_eq!("200-299".parse(), Ok(range(200, 299)));
        assert_eq!("301-301".parse(), Ok(range(301, 301)));
        assert_eq!("100-599".parse(), Ok(range(100, 599)));
    }

    #[test]
    fn rejects_invalid_input() {
        let cases = [
            ("", "not a three-digit status code"),
            ("6xx", "not a three-digit status code"),
            ("0xx", "not a three-digit status code"),
            ("2x", "not a three-digit status code"),
            ("abc", "not a three-digit status code"),
            ("20", "not a three-digit status code"),
            ("2000", "not a three-digit status code"),
            ("+200", "not a three-digit status code"),
            (" 200", "not a three-digit status code"),
            ("200-", "not a three-digit status code"),
            ("-200", "not a three-digit status code"),
            ("200-299-300", "not a three-digit status code"),
            ("099", "outside 100-599"),
            ("600", "outside 100-599"),
            ("200-600", "outside 100-599"),
            ("299-200", "starts at 299, after its end 200"),
        ];
        for (input, reason) in cases {
            let msg = input.parse::<StatusRange>().expect_err(input).to_string();
            assert!(msg.starts_with(&format!("invalid status range `{input}`")), "{msg}");
            assert!(msg.contains(reason), "{input}: {msg}");
        }
    }

    #[test]
    fn contains_is_inclusive() {
        let ok = range(200, 299);
        assert!(ok.contains(200));
        assert!(ok.contains(299));
        assert!(!ok.contains(199));
        assert!(!ok.contains(300));
    }

    #[test]
    fn displays_shortest_form_and_round_trips() {
        for (input, shown) in
            [("2xx", "2xx"), ("200-299", "2xx"), ("404", "404"), ("200-204", "200-204")]
        {
            let parsed: StatusRange = input.parse().unwrap();
            assert_eq!(parsed.to_string(), shown);
            assert_eq!(shown.parse(), Ok(parsed));
        }
    }
}
