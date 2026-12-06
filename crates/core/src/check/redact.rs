//! Hiding secrets in what a check's [`std::fmt::Debug`] and its rule errors
//! show: URL credentials and header values.

use std::{borrow::Cow, collections::BTreeMap};

/// The query parameters whose values [`redact_url`] hides.
///
/// A key matches without regard to ASCII case, after URL parsers' own reading of it: tabs
/// and newlines dropped, `%XX` escapes decoded and `+` read as a space.
pub const SECRET_QUERY_KEYS: [&str; 8] =
    ["password", "token", "access_token", "api_key", "apikey", "key", "secret", "auth"];

/// `url` with its credentials replaced by `***`.
///
/// - The password in the userinfo: `postgres://app:s3cret@db/app` becomes
///   `postgres://app:***@db/app`.
/// - A userinfo with no `:`, whole: `wss://TOKEN@host/ws` becomes
///   `wss://***@host/ws`. The URL cannot tell a user name from a token
///   there, so it is taken for a token; `mysql://root@db` shows as
///   `mysql://***@db` too.
/// - The value of every query parameter named in [`SECRET_QUERY_KEYS`]:
///   `https://h/health?token=s3cret` becomes `https://h/health?token=***`.
///
/// Text without `://` after a valid scheme is not read as a URL, so all of it
/// is shown as `***`: it may still hold a password, as `postgres:/app:s3cret@db`
/// and `postgres:/app:s3cret@db?next=https://example.com` do. An `@`
/// after the authority makes it ambiguous where the userinfo ends, as in
/// `mysql://app:sec/ret@db`, so all of it after the scheme is shown as `***`.
#[must_use = "the redacted URL is returned; showing `url` itself leaks its secrets"]
pub fn redact_url(url: &str) -> Cow<'_, str> {
    let Some((scheme, rest)) = url.split_once("://") else { return Cow::Borrowed("***") };
    if !is_scheme(scheme) {
        return Cow::Borrowed("***");
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let tail = rest.get(authority.len()..).unwrap_or_default();
    if tail.contains('@') {
        return Cow::Owned(format!("{scheme}://***"));
    }
    let query = redact_query(tail);
    match (authority.rsplit_once('@'), query) {
        (None, Cow::Borrowed(_)) => Cow::Borrowed(url),
        (None, Cow::Owned(tail)) => Cow::Owned(format!("{scheme}://{authority}{tail}")),
        (Some((userinfo, host)), tail) => match userinfo.split_once(':') {
            Some((user, _)) => Cow::Owned(format!("{scheme}://{user}:***@{host}{tail}")),
            None => Cow::Owned(format!("{scheme}://***@{host}{tail}")),
        },
    }
}

/// Whether `text` is a URL scheme: a letter, then letters, digits, `+`, `-`
/// or `.`.
fn is_scheme(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// The path, query and fragment of a URL with the value of every query
/// parameter named in [`SECRET_QUERY_KEYS`] replaced by `***`.
fn redact_query(tail: &str) -> Cow<'_, str> {
    let Some((path, after)) = tail.split_once('?') else { return Cow::Borrowed(tail) };
    let (query, fragment) = after.find('#').map_or((after, ""), |at| after.split_at(at));
    if !query.split('&').any(|pair| secret_key(pair).is_some()) {
        return Cow::Borrowed(tail);
    }
    let query: Vec<Cow<'_, str>> = query
        .split('&')
        .map(|pair| secret_key(pair).map_or(Cow::Borrowed(pair), |key| format!("{key}=***").into()))
        .collect();
    Cow::Owned(format!("{path}?{}{fragment}", query.join("&")))
}

/// The entry of [`SECRET_QUERY_KEYS`] that the key of `pair` (`key=value`)
/// names, if any.
fn secret_key(pair: &str) -> Option<&'static str> {
    let (key, _) = pair.split_once('=')?;
    // URL parsers drop ASCII tabs and newlines before they read the key.
    let key: String = key.chars().filter(|c| !matches!(c, '\t' | '\n' | '\r')).collect();
    let key = percent_decoded(&key);
    SECRET_QUERY_KEYS.into_iter().find(|secret| key.eq_ignore_ascii_case(secret.as_bytes()))
}

/// `text` with its `%XX` escapes decoded and `+` read as a space, as URL
/// query parsers read a parameter name: `%70assword` is `password`.
fn percent_decoded(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        let escaped = tail
            .get(..2)
            .filter(|hex| byte == b'%' && hex.iter().all(u8::is_ascii_hexdigit))
            .and_then(|hex| u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok());
        if let Some(decoded) = escaped {
            out.push(decoded);
            rest = tail.get(2..).unwrap_or_default();
        } else {
            out.push(if byte == b'+' { b' ' } else { byte });
            rest = tail;
        }
    }
    out
}

/// `headers` with every value shown as `***`, for a [`std::fmt::Debug`]
/// that must not print an `Authorization` header's credentials.
pub(super) fn header_names(headers: &BTreeMap<String, String>) -> BTreeMap<&str, &str> {
    headers.keys().map(|name| (name.as_str(), "***")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_are_redacted_in_debug_output() {
        assert_eq!(
            redact_url("postgres://app:s3cret@db:5432/app?x=1"),
            "postgres://app:***@db:5432/app?x=1"
        );
        assert_eq!(redact_url("redis://:p@ss@cache/0"), "redis://:***@cache/0");
        assert_eq!(redact_url("redis://cache/0"), "redis://cache/0");
        assert_eq!(redact_url("not a url"), "***");
        assert_eq!(redact_url("postgres:/app:s3cret@db/app"), "***");
        assert_eq!(redact_url("mysql://app:sec/ret@db/app"), "mysql://***");
        assert_eq!(redact_url("postgres:/app:s3cret@db/app?next=https://example.com"), "***");
        assert_eq!(redact_url("postgres://app:s3?cret@db/app"), "postgres://***");
        assert_eq!(redact_url("postgres://app:p@x/y@db/app"), "postgres://***");
        assert_eq!(
            redact_url("postgres://db/app?sslmode=require&password=s3cret#f"),
            "postgres://db/app?sslmode=require&password=***#f"
        );
        assert_eq!(
            redact_url("postgres://app:pw@db/app?password=s3cret"),
            "postgres://app:***@db/app?password=***"
        );
        assert_eq!(redact_url("postgres://db/app?passwords=x"), "postgres://db/app?passwords=x");
        assert_eq!(
            redact_url("postgres://db/app?x=%41&%70assword=s3cret"),
            "postgres://db/app?x=%41&password=***"
        );
        assert_eq!(
            redact_url("postgres://db/app?pass%2Bword=x"),
            "postgres://db/app?pass%2Bword=x"
        );
        assert_eq!(redact_url("postgres://db/app?pass\tword=x"), "postgres://db/app?password=***");
    }

    #[test]
    fn a_userinfo_without_a_password_is_hidden_whole() {
        assert_eq!(redact_url("wss://TOKEN@host/ws"), "wss://***@host/ws");
        assert_eq!(redact_url("https://sk_live_x@api.example.com"), "https://***@api.example.com");
        assert_eq!(redact_url("mysql://root@db"), "mysql://***@db");
        assert_eq!(redact_url("wss://T@h/ws?token=s3cret"), "wss://***@h/ws?token=***");
    }

    #[test]
    fn every_secret_query_key_is_redacted() {
        for key in SECRET_QUERY_KEYS {
            let url = format!("https://h/health?a=1&{key}=s3cret#top");
            assert_eq!(redact_url(&url), format!("https://h/health?a=1&{key}=***#top"), "{key}");
            let shouted = format!("https://h/health?{}=s3cret", key.to_ascii_uppercase());
            assert_eq!(redact_url(&shouted), format!("https://h/health?{key}=***"), "{key}");
        }
        assert_eq!(redact_url("https://h/?%74oken=s3cret"), "https://h/?token=***");
        assert_eq!(redact_url("https://h/?api\n_key=s3cret"), "https://h/?api_key=***");
        assert_eq!(redact_url("https://h/?tokens=x&keys=y"), "https://h/?tokens=x&keys=y");
    }
}
