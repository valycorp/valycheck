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
    /// The body contains this text, which is never empty when deserialized:
    /// an empty text would hold for every body, so it is refused at load.
    #[serde(deserialize_with = "body_contains_text")]
    BodyContains(String),
    /// The body does not contain this text, which is never empty when
    /// deserialized: an empty text is in every body, so the check could
    /// never pass, and it is refused at load.
    #[serde(deserialize_with = "body_not_contains_text")]
    BodyNotContains(String),
    /// The JSON body has a value at `pointer` that compares to `value` with
    /// `op`.
    JsonPointer {
        /// Where to look, such as `/data/status`.
        pointer: JsonPointer,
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

/// The text of a `body_contains` assertion, refused when empty.
fn body_contains_text<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<String, D::Error> {
    non_empty_text(deserializer, "body_contains")
}

/// The text of a `body_not_contains` assertion, refused when empty.
fn body_not_contains_text<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<String, D::Error> {
    non_empty_text(deserializer, "body_not_contains")
}

fn non_empty_text<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
    assertion: &str,
) -> Result<String, D::Error> {
    let text = String::deserialize(deserializer)?;
    if text.is_empty() {
        return Err(serde::de::Error::custom(format!("{assertion} text must not be empty")));
    }
    Ok(text)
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

/// An inclusive range of HTTP status codes within
/// [`StatusRange::MIN_CODE`]-[`StatusRange::MAX_CODE`].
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

/// The status classes and the codes each covers, from
/// [`StatusRange::MIN_CODE`] to [`StatusRange::MAX_CODE`].
const CLASSES: [(&str, u16, u16); 5] = [
    ("1xx", StatusRange::MIN_CODE, 199),
    ("2xx", 200, 299),
    ("3xx", 300, 399),
    ("4xx", 400, 499),
    ("5xx", 500, StatusRange::MAX_CODE),
];

impl StatusRange {
    /// The lowest status code HTTP defines, the first of class 1xx (RFC 9110,
    /// section 15).
    pub const MIN_CODE: u16 = 100;
    /// The highest status code HTTP defines, the last of class 5xx (RFC 9110,
    /// section 15).
    pub const MAX_CODE: u16 = 599;

    /// Whether `code` is in the range.
    #[must_use = "a status code never compared with the range is never judged"]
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
    let (min, max) = (StatusRange::MIN_CODE, StatusRange::MAX_CODE);
    if (min..=max).contains(&n) {
        Ok(n)
    } else {
        Err(err(format!("status code {n} is outside {min}-{max}")))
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

/// An RFC 6901 JSON pointer, such as `/data/status`: empty (the whole
/// document), or `/` and a key or index per level, where `~` appears only as
/// `~0` (a `~` in a key) or `~1` (a `/` in a key).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct JsonPointer(String);

const EXPECTED_POINTER: &str = "expected a JSON pointer such as \"/data/status\"";

impl JsonPointer {
    /// The pointer as written.
    #[must_use = "reading the pointer has no effect on its own"]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// `s` repaired into a pointer, for text stored before pointers were
    /// validated, when the web form accepted any text: a missing leading `/`
    /// is added (`status` becomes `/status`, the key it evidently meant), and
    /// a `~` that is not `~0` or `~1` becomes `~0`, the literal `~` it was
    /// looked up as then. A valid pointer comes back unchanged.
    #[must_use = "the converted pointer is returned; `s` itself is not changed"]
    pub fn from_legacy(s: &str) -> Self {
        let mut out = String::with_capacity(s.len().saturating_add(1));
        if !s.is_empty() && !s.starts_with('/') {
            out.push('/');
        }
        let mut chars = s.chars().peekable();
        while let Some(c) = chars.next() {
            out.push(c);
            if c == '~' && !matches!(chars.peek(), Some('0' | '1')) {
                out.push('0');
            }
        }
        Self(out)
    }
}

impl FromStr for JsonPointer {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let err = |reason: &str| {
            ParseError::new("JSON pointer", s, format!("{EXPECTED_POINTER}; {reason}"))
        };
        if !s.is_empty() && !s.starts_with('/') {
            return Err(err("it must start with `/`"));
        }
        if !s.split('~').skip(1).all(|after| after.starts_with(['0', '1'])) {
            return Err(err("`~` must be written `~0`, and `/` within a key `~1`"));
        }
        Ok(Self(s.to_owned()))
    }
}

impl fmt::Display for JsonPointer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

crate::parse::serde_via_string!(StatusRange, JsonPointer);

#[cfg(test)]
mod tests {
    use super::*;

    fn range(lo: u16, hi: u16) -> StatusRange {
        StatusRange { lo, hi }
    }

    #[test]
    fn an_empty_body_text_is_refused_at_load() {
        type One = std::collections::BTreeMap<String, Assertion>;
        for kind in ["body_contains", "body_not_contains"] {
            let err = toml::from_str::<One>(&format!(r#"assert = {{ {kind} = "" }}"#)).unwrap_err();
            let expected = format!("{kind} text must not be empty");
            assert!(err.message().contains(&expected), "{err}");
            let json = format!(r#"{{"{kind}": ""}}"#);
            let err = serde_json::from_str::<Assertion>(&json).unwrap_err().to_string();
            assert!(err.contains(&expected), "{err}");
            let json = format!(r#"{{"{kind}": "ok"}}"#);
            assert!(serde_json::from_str::<Assertion>(&json).is_ok(), "{json}");
        }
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
        let outside = format!("outside {}-{}", StatusRange::MIN_CODE, StatusRange::MAX_CODE);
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
            ("099", outside.as_str()),
            ("600", outside.as_str()),
            ("200-600", outside.as_str()),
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
    fn json_pointers_follow_rfc_6901() {
        for ok in ["", "/", "/data/status", "/a~0b/c~1d", "/items/0"] {
            assert_eq!(ok.parse::<JsonPointer>().unwrap().to_string(), ok);
        }
        for (bad, reason) in [
            ("status", "it must start with `/`"),
            ("/a~b", "`~` must be written `~0`"),
            ("/a~", "`~` must be written `~0`"),
        ] {
            let msg = bad.parse::<JsonPointer>().expect_err(bad).to_string();
            assert!(msg.starts_with(&format!("invalid JSON pointer `{bad}`")), "{msg}");
            assert!(msg.contains(EXPECTED_POINTER) && msg.contains(reason), "{msg}");
        }
    }

    #[test]
    fn legacy_pointers_are_repaired_into_valid_ones() {
        for (legacy, repaired) in [
            ("status", "/status"),
            ("data/status", "/data/status"),
            ("/a~b", "/a~0b"),
            ("a~", "/a~0"),
            ("/a~0b/c~1d", "/a~0b/c~1d"),
            ("", ""),
            ("/", "/"),
        ] {
            let pointer = JsonPointer::from_legacy(legacy);
            assert_eq!(pointer.as_str(), repaired, "{legacy}");
            assert_eq!(repaired.parse::<JsonPointer>(), Ok(pointer), "{legacy}");
        }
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
