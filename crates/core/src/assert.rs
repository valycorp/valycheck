//! Evaluating [`Assertion`]s against what an HTTP check received.

use std::{cell::OnceCell, cmp::Ordering, fmt, time::Duration};

use jiff::{SignedDuration, Timestamp};
use serde_json::Value;

use crate::{Assertion, Cmp, JsonPointer, Oid, SnmpExpect};

/// What an HTTP check saw, as much of it as assertions look at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    /// The status code.
    pub status: u16,
    /// The body, as received.
    pub body: Vec<u8>,
    /// How long the response took to arrive.
    pub elapsed: Duration,
    /// When the server's TLS certificate expires; `None` over plain HTTP.
    pub cert_expires_at: Option<Timestamp>,
}

/// Why a response, or a value a check read, does not meet what the check
/// expects: a stable phrase such as `status 503 not in 2xx`, which becomes the
/// beat message of a down check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownReason(String);

impl DownReason {
    fn new(reason: impl Into<String>) -> Self {
        Self(reason.into())
    }
}

impl fmt::Display for DownReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for DownReason {}

impl From<DownReason> for String {
    fn from(reason: DownReason) -> Self {
        reason.0
    }
}

/// The body parsed as JSON, once for all the assertions on one response;
/// `None` inside when it is not JSON.
type ParsedBody = OnceCell<Option<Value>>;

/// Whether `response` meets every one of `assertions`; the error is why the
/// first of them, in order, does not. `now` is the time certificate expiry is
/// measured from. The body is parsed as JSON at most once.
///
/// # Errors
///
/// The reason of the first assertion the response fails.
pub fn first_failure(
    assertions: &[Assertion],
    response: &HttpResponse,
    now: Timestamp,
) -> Result<(), DownReason> {
    let json = ParsedBody::new();
    assertions.iter().try_for_each(|assertion| assertion.judge(response, now, &json))
}

impl Assertion {
    /// Whether `response` meets this assertion, measuring certificate expiry
    /// from `now`; the error is the reason it does not.
    ///
    /// The reason strings are stable, since they become beat messages:
    ///
    /// - `status 503 not in 2xx`
    /// - `body does not contain "ok"` and `body contains "error"`
    /// - `body is not JSON`, `no JSON value at /status`,
    ///   `/status is "down", expected == "ok"` and
    ///   `/count is "x", which cannot be compared with < 3`
    /// - `response took 812ms, over the 500ms limit`
    /// - `no TLS certificate`, `certificate expired at 2026-01-01T00:00:00Z` and
    ///   `certificate expires at 2026-01-05T00:00:00Z, less than 14 days away`
    ///
    /// JSON numbers compare by value, so `3` equals `3.0`; strings order
    /// lexicographically; any other pair only compares for (in)equality.
    ///
    /// # Errors
    ///
    /// The reason, when the response does not meet the assertion.
    pub fn evaluate(&self, response: &HttpResponse, now: Timestamp) -> Result<(), DownReason> {
        self.judge(response, now, &ParsedBody::new())
    }

    /// [`evaluate`](Self::evaluate), reading the body as JSON from `json`.
    fn judge(
        &self,
        response: &HttpResponse,
        now: Timestamp,
        json: &ParsedBody,
    ) -> Result<(), DownReason> {
        let down = |reason: String| -> Result<(), DownReason> { Err(DownReason::new(reason)) };
        match self {
            Self::Status(range) if range.contains(response.status) => Ok(()),
            Self::Status(range) => down(format!("status {} not in {range}", response.status)),
            Self::BodyContains(text) if contains(&response.body, text) => Ok(()),
            Self::BodyContains(text) => down(format!("body does not contain {text:?}")),
            Self::BodyNotContains(text) if contains(&response.body, text) => {
                down(format!("body contains {text:?}"))
            }
            Self::BodyNotContains(_) => Ok(()),
            Self::JsonPointer { pointer, op, value } => {
                let json = json.get_or_init(|| serde_json::from_slice(&response.body).ok());
                json_pointer(json.as_ref(), pointer, *op, value)
            }
            Self::ResponseTime { max } if response.elapsed <= max.as_duration() => Ok(()),
            Self::ResponseTime { max } => down(format!(
                "response took {}, over the {max} limit",
                elapsed(response.elapsed, max.as_duration())
            )),
            Self::CertExpiresAfter { days } => {
                cert_expires_after(response.cert_expires_at, *days, now)
            }
        }
    }
}

/// `elapsed` in whole milliseconds, or exactly when those would not show that
/// it is over `limit`.
fn elapsed(elapsed: Duration, limit: Duration) -> String {
    if elapsed.as_millis() > limit.as_millis() {
        format!("{}ms", elapsed.as_millis())
    } else {
        format!("{elapsed:?}")
    }
}

/// Whether `body` contains the bytes of `text`; the body need not be UTF-8.
fn contains(body: &[u8], text: &str) -> bool {
    let needle = text.as_bytes();
    needle.is_empty() || body.windows(needle.len()).any(|window| window == needle)
}

fn json_pointer(
    json: Option<&Value>,
    pointer: &JsonPointer,
    op: Cmp,
    expected: &Value,
) -> Result<(), DownReason> {
    let json = json.ok_or_else(|| DownReason::new("body is not JSON"))?;
    let actual = json
        .pointer(pointer.as_str())
        .ok_or_else(|| DownReason::new(format!("no JSON value at {pointer}")))?;
    compare(pointer.as_str(), op, actual, expected)
}

/// The most of a received value a down reason quotes, in bytes. The server
/// or agent chooses the value's size, and the reason is stored with every
/// result and sent in notifications.
const MAX_SHOWN: usize = 256;

/// `value` as JSON, cut at a character boundary to [`MAX_SHOWN`] bytes and
/// ended with `…` when it is longer.
fn shown(value: &Value) -> String {
    let mut text = value.to_string();
    if text.len() > MAX_SHOWN {
        text.truncate(text.floor_char_boundary(MAX_SHOWN));
        text.push('…');
    }
    text
}

/// Whether `actual op expected` holds; the error is why not, naming the value
/// `subject`: `/status is "down", expected == "ok"`.
fn compare(
    subject: impl fmt::Display,
    op: Cmp,
    actual: &Value,
    expected: &Value,
) -> Result<(), DownReason> {
    let symbol = symbol(op);
    match holds(op, actual, expected) {
        Some(true) => Ok(()),
        Some(false) => Err(DownReason::new(format!(
            "{subject} is {}, expected {symbol} {expected}",
            shown(actual)
        ))),
        None => Err(DownReason::new(format!(
            "{subject} is {}, which cannot be compared with {symbol} {expected}",
            shown(actual)
        ))),
    }
}

impl SnmpExpect {
    /// Whether `actual`, the value read at `oid`, meets this expectation,
    /// compared as a JSON pointer assertion compares; the error is the reason
    /// it does not: `1.3.6.1.2.1.2.2.1.8.1 is 2, expected == 1`.
    ///
    /// # Errors
    ///
    /// The reason, when the value does not meet the expectation.
    pub fn evaluate(&self, oid: &Oid, actual: &Value) -> Result<(), DownReason> {
        compare(oid, self.op, actual, &self.value)
    }
}

/// Whether `actual op expected` holds; `None` when an ordering is asked of
/// values that have none.
fn holds(op: Cmp, actual: &Value, expected: &Value) -> Option<bool> {
    let ordered = || ordering(actual, expected);
    match op {
        Cmp::Eq => Some(equal(actual, expected)),
        Cmp::Ne => Some(!equal(actual, expected)),
        Cmp::Lt => ordered().map(Ordering::is_lt),
        Cmp::Le => ordered().map(Ordering::is_le),
        Cmp::Gt => ordered().map(Ordering::is_gt),
        Cmp::Ge => ordered().map(Ordering::is_ge),
    }
}

/// Equality by [`ordering`] where it applies, so numbers nested in arrays and
/// objects compare by value too.
fn equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| equal(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(key, a)| b.get(key).is_some_and(|b| equal(a, b)))
        }
        _ => ordering(a, b).map_or_else(|| a == b, Ordering::is_eq),
    }
}

/// Numbers order by value, strings lexicographically; nothing else orders.
fn ordering(a: &Value, b: &Value) -> Option<Ordering> {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => numbers(a, b),
        (Value::String(a), Value::String(b)) => Some(a.cmp(b)),
        _ => None,
    }
}

/// Numbers by value, without rounding an integer through `f64`.
fn numbers(a: &serde_json::Number, b: &serde_json::Number) -> Option<Ordering> {
    let exact = |n: &serde_json::Number| integer(n).or_else(|| whole(n.as_f64()?));
    match (exact(a), exact(b)) {
        (Some(a), Some(b)) => Some(a.cmp(&b)),
        // At most one side is an integer; the other has a fractional part or
        // lies beyond i128, so rounding the integer to f64 keeps its order and
        // cannot make the two equal.
        _ => a.as_f64()?.partial_cmp(&b.as_f64()?),
    }
}

/// An integer JSON number, exactly; `as_f64` rounds beyond 2^53.
fn integer(number: &serde_json::Number) -> Option<i128> {
    number.as_i64().map(i128::from).or_else(|| number.as_u64().map(i128::from))
}

/// `value` as an exact integer, when it is a whole number within i128.
fn whole(value: f64) -> Option<i128> {
    const FRACTION: u64 = (1 << 52) - 1;
    const IMPLICIT_ONE: u64 = 1 << 52;
    // A finite f64 is `mantissa * 2^(biased - BIAS)`.
    const BIAS: u32 = 1075;
    if value == 0.0 {
        return Some(0);
    }
    if !value.is_finite() || value.fract() != 0.0 {
        return None;
    }
    let bits = value.to_bits();
    let biased = u32::try_from((bits >> 52) & 0x7ff).ok()?;
    let mantissa = i128::from((bits & FRACTION) | IMPLICIT_ONE);
    let magnitude = match biased.checked_sub(BIAS) {
        // A 53-bit mantissa shifted by up to 74 stays below 2^127.
        Some(shift) if shift <= 74 => mantissa.checked_shl(shift)?,
        Some(_) => return None,
        None => mantissa.checked_shr(BIAS.checked_sub(biased)?)?,
    };
    if value.is_sign_negative() { magnitude.checked_neg() } else { Some(magnitude) }
}

const fn symbol(op: Cmp) -> &'static str {
    match op {
        Cmp::Eq => "==",
        Cmp::Ne => "!=",
        Cmp::Lt => "<",
        Cmp::Le => "<=",
        Cmp::Gt => ">",
        Cmp::Ge => ">=",
    }
}

/// Whether a certificate expiring at `expires_at` has `days` days left.
///
/// `expires_at` is `None` when there was no certificate, and the days are
/// counted from `now`. The error is the reason, as
/// [`Assertion::CertExpiresAfter`] words it.
///
/// # Errors
///
/// `no TLS certificate`, `certificate expired at ...` or
/// `certificate expires at ..., less than N days away`.
pub fn cert_expires_after(
    expires_at: Option<Timestamp>,
    days: u16,
    now: Timestamp,
) -> Result<(), DownReason> {
    let expires_at = expires_at.ok_or_else(|| DownReason::new("no TLS certificate"))?;
    let left = expires_at.duration_since(now);
    if !left.is_positive() {
        return Err(DownReason::new(format!("certificate expired at {expires_at}")));
    }
    let wanted = SignedDuration::from_hours(i64::from(days).saturating_mul(24));
    if left < wanted {
        return Err(DownReason::new(format!(
            "certificate expires at {expires_at}, less than {days} days away"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn now() -> Timestamp {
        "2026-01-01T00:00:00Z".parse().unwrap()
    }

    fn response(body: &str) -> HttpResponse {
        HttpResponse {
            status: 200,
            body: body.as_bytes().to_vec(),
            elapsed: Duration::from_millis(120),
            cert_expires_at: Some("2026-03-01T00:00:00Z".parse().unwrap()),
        }
    }

    fn check(assertion: &Assertion, response: &HttpResponse) -> Result<(), String> {
        assertion.evaluate(response, now()).map_err(|reason| reason.to_string())
    }

    fn pointer(pointer: &str, op: Cmp, value: Value) -> Assertion {
        Assertion::JsonPointer { pointer: pointer.parse().unwrap(), op, value }
    }

    #[test]
    fn status() {
        let assertion = Assertion::Status("2xx".parse().unwrap());
        assert_eq!(check(&assertion, &response("")), Ok(()));
        let unavailable = HttpResponse { status: 503, ..response("") };
        assert_eq!(check(&assertion, &unavailable), Err("status 503 not in 2xx".to_owned()));
        let exact = Assertion::Status("204".parse().unwrap());
        assert_eq!(check(&exact, &response("")), Err("status 200 not in 204".to_owned()));
    }

    #[test]
    fn body_contains() {
        let assertion = Assertion::BodyContains("ok".to_owned());
        assert_eq!(check(&assertion, &response("all ok here")), Ok(()));
        assert_eq!(
            check(&assertion, &response("nope")),
            Err(r#"body does not contain "ok""#.to_owned())
        );
        assert_eq!(check(&Assertion::BodyContains(String::new()), &response("")), Ok(()));
    }

    #[test]
    fn body_contains_works_on_bytes_that_are_not_utf8() {
        let raw = HttpResponse { body: vec![0xff, b'o', b'k', 0xfe], ..response("") };
        assert_eq!(check(&Assertion::BodyContains("ok".to_owned()), &raw), Ok(()));
    }

    #[test]
    fn body_not_contains() {
        let assertion = Assertion::BodyNotContains("error".to_owned());
        assert_eq!(check(&assertion, &response("fine")), Ok(()));
        assert_eq!(
            check(&assertion, &response("an error occurred")),
            Err(r#"body contains "error""#.to_owned())
        );
    }

    #[test]
    fn json_pointer_passes() {
        let body = response(r#"{"status":"ok","count":3,"ratio":0.5,"tags":["a"]}"#);
        let passing = [
            pointer("/status", Cmp::Eq, json!("ok")),
            pointer("/status", Cmp::Ne, json!("down")),
            pointer("/count", Cmp::Eq, json!(3.0)),
            pointer("/count", Cmp::Ge, json!(3)),
            pointer("/count", Cmp::Gt, json!(2)),
            pointer("/count", Cmp::Le, json!(3)),
            pointer("/ratio", Cmp::Lt, json!(1)),
            pointer("/tags", Cmp::Eq, json!(["a"])),
            pointer("/tags/0", Cmp::Ge, json!("a")),
        ];
        for assertion in passing {
            assert_eq!(check(&assertion, &body), Ok(()), "{assertion:?}");
        }
    }

    #[test]
    fn json_pointer_compares_nested_numbers_by_value() {
        let body = response(r#"{"counts":[3,4],"limits":{"max":3}}"#);
        let passing = [
            pointer("/counts", Cmp::Eq, json!([3.0, 4])),
            pointer("/counts", Cmp::Ne, json!([3])),
            pointer("/counts", Cmp::Ne, json!([4, 3])),
            pointer("/limits", Cmp::Eq, json!({"max": 3.0})),
            pointer("/limits", Cmp::Ne, json!({"min": 3})),
            pointer("/limits", Cmp::Ne, json!({"max": 3, "min": 1})),
        ];
        for assertion in passing {
            assert_eq!(check(&assertion, &body), Ok(()), "{assertion:?}");
        }
    }

    #[test]
    fn json_pointer_compares_large_integers_exactly() {
        let body = response(r#"{"id":9007199254740993,"neg":-9007199254740993}"#);
        let cases = [
            (pointer("/id", Cmp::Gt, json!(9_007_199_254_740_992_u64)), true),
            (pointer("/id", Cmp::Eq, json!(9_007_199_254_740_992_u64)), false),
            (pointer("/neg", Cmp::Lt, json!(-9_007_199_254_740_992_i64)), true),
            (pointer("/neg", Cmp::Lt, json!(u64::MAX)), true),
            (pointer("/id", Cmp::Eq, json!(9_007_199_254_740_992.0)), false),
            (pointer("/id", Cmp::Gt, json!(9_007_199_254_740_992.0)), true),
            (pointer("/neg", Cmp::Lt, json!(-9_007_199_254_740_992.0)), true),
            (pointer("/id", Cmp::Lt, json!(1e300)), true),
        ];
        for (assertion, holds) in cases {
            assert_eq!(check(&assertion, &body).is_ok(), holds, "{assertion:?}");
        }
    }

    #[test]
    fn json_pointer_fails_with_stable_reasons() {
        let body = response(r#"{"status":"down","count":2,"name":"x"}"#);
        let cases = [
            (pointer("/status", Cmp::Eq, json!("ok")), r#"/status is "down", expected == "ok""#),
            (pointer("/count", Cmp::Ge, json!(3)), "/count is 2, expected >= 3"),
            (pointer("/count", Cmp::Ne, json!(2.0)), "/count is 2, expected != 2.0"),
            (pointer("/missing", Cmp::Eq, json!(1)), "no JSON value at /missing"),
            (
                pointer("/name", Cmp::Lt, json!(3)),
                r#"/name is "x", which cannot be compared with < 3"#,
            ),
        ];
        for (assertion, reason) in cases {
            assert_eq!(check(&assertion, &body), Err(reason.to_owned()));
        }
        let not_json = pointer("/status", Cmp::Eq, json!("ok"));
        assert_eq!(check(&not_json, &response("<html>")), Err("body is not JSON".to_owned()));
    }

    #[test]
    fn response_time() {
        let assertion = Assertion::ResponseTime { max: "500ms".parse().unwrap() };
        assert_eq!(check(&assertion, &response("")), Ok(()));
        let at_limit = HttpResponse { elapsed: Duration::from_millis(500), ..response("") };
        assert_eq!(check(&assertion, &at_limit), Ok(()));
        let slow = HttpResponse { elapsed: Duration::from_micros(812_400), ..response("") };
        assert_eq!(
            check(&assertion, &slow),
            Err("response took 812ms, over the 500ms limit".to_owned())
        );
        let just_over = HttpResponse { elapsed: Duration::from_micros(500_001), ..response("") };
        assert_eq!(
            check(&assertion, &just_over),
            Err("response took 500.001ms, over the 500ms limit".to_owned())
        );
    }

    #[test]
    fn cert_expires_after() {
        let assertion = Assertion::CertExpiresAfter { days: 14 };
        let expiring =
            |at: &str| HttpResponse { cert_expires_at: Some(at.parse().unwrap()), ..response("") };
        assert_eq!(check(&assertion, &response("")), Ok(()));
        assert_eq!(check(&assertion, &expiring("2026-01-15T00:00:00Z")), Ok(()));
        assert_eq!(
            check(&assertion, &expiring("2026-01-14T23:59:59Z")),
            Err("certificate expires at 2026-01-14T23:59:59Z, less than 14 days away".to_owned())
        );
        assert_eq!(
            check(&assertion, &expiring("2026-01-01T00:00:00Z")),
            Err("certificate expired at 2026-01-01T00:00:00Z".to_owned())
        );
        let plain = HttpResponse { cert_expires_at: None, ..response("") };
        assert_eq!(check(&assertion, &plain), Err("no TLS certificate".to_owned()));
    }

    #[test]
    fn first_failure_is_the_first_in_order() {
        let assertions = [
            Assertion::Status("2xx".parse().unwrap()),
            Assertion::BodyContains("ok".to_owned()),
            Assertion::BodyNotContains("error".to_owned()),
        ];
        assert_eq!(first_failure(&assertions, &response("ok"), now()), Ok(()));
        let failure = first_failure(&assertions, &response("error"), now()).unwrap_err();
        assert_eq!(failure.to_string(), r#"body does not contain "ok""#);
        assert_eq!(first_failure(&[], &response(""), now()), Ok(()));
    }

    #[test]
    fn a_received_value_is_quoted_up_to_a_bound() {
        let huge = "é".repeat(100_000);
        let oid: Oid = "1.3.6.1.2.1.1.1.0".parse().unwrap();
        let snmp = SnmpExpect { op: Cmp::Eq, value: json!("up") }
            .evaluate(&oid, &json!(huge))
            .unwrap_err()
            .to_string();
        let body = response(&json!({ "status": huge }).to_string());
        let http = check(&pointer("/status", Cmp::Eq, json!("up")), &body).unwrap_err();
        for reason in [snmp, http] {
            assert!(reason.len() < MAX_SHOWN + 100, "{} bytes", reason.len());
            assert!(reason.contains("…, expected == \"up\""), "{reason}");
        }
        // A short value is quoted whole.
        let short = SnmpExpect { op: Cmp::Eq, value: json!(1) }.evaluate(&oid, &json!(2));
        assert_eq!(short.unwrap_err().to_string(), "1.3.6.1.2.1.1.1.0 is 2, expected == 1");
    }

    #[test]
    fn snmp_expectations_compare_like_json_pointers() {
        let oid: Oid = "1.3.6.1.2.1.2.2.1.8.1".parse().unwrap();
        let expect = |op, value| SnmpExpect { op, value };
        assert_eq!(expect(Cmp::Eq, json!(1)).evaluate(&oid, &json!(1)), Ok(()));
        assert_eq!(expect(Cmp::Ge, json!(100)).evaluate(&oid, &json!(4_294_967_295_u64)), Ok(()));
        assert_eq!(
            expect(Cmp::Eq, json!(1)).evaluate(&oid, &json!(2)).unwrap_err().to_string(),
            "1.3.6.1.2.1.2.2.1.8.1 is 2, expected == 1"
        );
        assert_eq!(
            expect(Cmp::Lt, json!(3)).evaluate(&oid, &json!("up")).unwrap_err().to_string(),
            "1.3.6.1.2.1.2.2.1.8.1 is \"up\", which cannot be compared with < 3"
        );
    }
}
