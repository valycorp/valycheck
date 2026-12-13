//! Hiding secrets in what a check's [`std::fmt::Debug`] and its rule errors
//! show: URL credentials and header values.

use std::{borrow::Cow, collections::BTreeMap};

/// The words that mark a query parameter as secret: [`redact_url`] hides the
/// value of every parameter whose key contains one.
///
/// A key is read as URL parsers read it (tabs and newlines dropped, `%XX`
/// escapes decoded, `+` read as a space), then compared without regard to
/// ASCII case and with everything but ASCII letters and digits left out. So
/// `X-Api-Key`, `access-token`, `client_secret`, `auth_token`, `sig` and `pwd`
/// all match. A key that only happens to contain a word (`monkey`, `author`,
/// `design`) matches too: no list can name every key a credential goes by, so
/// the match leans towards hiding too much rather than too little.
pub const SECRET_QUERY_KEYS: [&str; 10] =
    ["pass", "pwd", "secret", "token", "key", "auth", "sig", "credential", "session", "jwt"];

/// `url` with its credentials replaced by `***`.
///
/// - The password in the userinfo: `postgres://app:s3cret@db/app` becomes
///   `postgres://app:***@db/app`.
/// - A userinfo with no `:`, whole: `wss://TOKEN@host/ws` becomes
///   `wss://***@host/ws`. The URL cannot tell a user name from a token
///   there, so it is taken for a token; `mysql://root@db` shows as
///   `mysql://***@db` too.
/// - The value of every query parameter whose key contains a word of
///   [`SECRET_QUERY_KEYS`], matched as that list's docs say:
///   `https://h/health?x-api-key=s3cret` becomes
///   `https://h/health?x-api-key=***`. Other values are shown, so `?v=2`
///   stays apart from `?v=3`. The key is shown as written when it is only
///   ASCII letters, digits, `-`, `_` and `.`, and as `***` otherwise.
///
/// Text without `://` after a valid scheme is not read as a URL, so all of it
/// is shown as `***`: it may still hold a password, as `postgres:/app:s3cret@db`
/// and `postgres:/app:s3cret@db?next=https://example.com` do. An `@`
/// after the authority makes it ambiguous where the userinfo ends, as in
/// `mysql://app:sec/ret@db`, so all of it after the scheme is shown as `***`.
///
/// # Secrets are redacted when shown, not when serialized
///
/// This, the checks' hand-written [`std::fmt::Debug`] and their rule errors
/// are the whole of the redaction. The secrets themselves (a push token, an
/// SNMP community, a URL's credentials, header values, a WebSocket's `send`)
/// stay plain `String`s, and the checks derive `Serialize` and `Clone`, by
/// decision: their serialized form is the one the store keeps
/// (`crates/store/src/monitors.rs`), which needs the secret, and the
/// scheduler keeps its own copy of a push check to match pushes against. A
/// secret newtype that serialized by default would mark those fields without
/// stopping any write, and one that did not would need a second serialized
/// form just for the store. So the boundary is this rule instead: a check, or
/// a `Monitor` holding one, is serialized for storage only. A response, log
/// line or event builds its own fields, as the web API does, and shows a
/// check through `Debug`.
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

/// The path, query and fragment of a URL with the value of every secret
/// query parameter (see [`SECRET_QUERY_KEYS`]) replaced by `***`.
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

/// The key of `pair` (`key=value`) as [`redact_query`] shows it, if the key
/// contains a word of [`SECRET_QUERY_KEYS`]: as written when it is only ASCII
/// letters, digits, `-`, `_` and `.`, and `***` otherwise, since an escaped
/// key may hide text of its own.
fn secret_key(pair: &str) -> Option<&str> {
    let (key, _) = pair.split_once('=')?;
    // URL parsers drop ASCII tabs and newlines before they read the key.
    let read: String = key.chars().filter(|c| !matches!(c, '\t' | '\n' | '\r')).collect();
    let folded: String = percent_decoded(&read)
        .into_iter()
        .filter(u8::is_ascii_alphanumeric)
        .map(|byte| char::from(byte.to_ascii_lowercase()))
        .collect();
    if !SECRET_QUERY_KEYS.iter().any(|word| folded.contains(word)) {
        return None;
    }
    let plain =
        key.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'));
    Some(if plain { key } else { "***" })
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
        assert_eq!(redact_url("postgres://db/app?passwords=x"), "postgres://db/app?passwords=***");
        assert_eq!(
            redact_url("postgres://db/app?x=%41&%70assword=s3cret"),
            "postgres://db/app?x=%41&***=***"
        );
        assert_eq!(redact_url("postgres://db/app?pass%2Bword=x"), "postgres://db/app?***=***");
        assert_eq!(redact_url("postgres://db/app?pass\tword=x"), "postgres://db/app?***=***");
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
            let shouted = key.to_ascii_uppercase();
            let url = format!("https://h/health?{shouted}=s3cret");
            assert_eq!(redact_url(&url), format!("https://h/health?{shouted}=***"), "{key}");
        }
        assert_eq!(redact_url("https://h/?%74oken=s3cret"), "https://h/?***=***");
        assert_eq!(redact_url("https://h/?api\n_key=s3cret"), "https://h/?***=***");
        assert_eq!(redact_url("https://h/?tokens=x&keys=y"), "https://h/?tokens=***&keys=***");
        assert_eq!(redact_url("https://h/?v=2&team=a"), "https://h/?v=2&team=a");
    }

    /// Keys outside a list of exact names: hyphenated, longer names holding a
    /// listed word, and abbreviations.
    const MISSED_KEYS: [&str; 15] = [
        "x-api-key",
        "access-token",
        "X-Auth-Token",
        "auth_token",
        "private_token",
        "client_secret",
        "private_key",
        "X-Amz-Credential",
        "sig",
        "signature",
        "X-Amz-Signature",
        "pwd",
        "passwd",
        "sessionid",
        "jwt",
    ];

    #[test]
    fn query_secrets_under_hyphenated_suffixed_and_abbreviated_keys_are_redacted() {
        for key in MISSED_KEYS {
            let url = format!("https://h/health?v=2&{key}=s3cret");
            assert_eq!(redact_url(&url), format!("https://h/health?v=2&{key}=***"), "{key}");
        }
    }

    #[test]
    fn query_secrets_under_any_secret_like_key_stay_out_of_debug_and_rule_errors() {
        use crate::check::{HttpCheck, WebSocketCheck, url_scheme};

        for key in MISSED_KEYS {
            let http = HttpCheck::new(format!("https://h/health?{key}=s3cret")).unwrap();
            let shown = format!("{http:?}");
            assert!(!shown.contains("s3cret") && shown.contains(&format!("{key}=***")), "{shown}");

            let ws = WebSocketCheck::new(format!("wss://h/ws?{key}=s3cret"), BTreeMap::new());
            let shown = format!("{:?}", ws.unwrap());
            assert!(!shown.contains("s3cret") && shown.contains(&format!("{key}=***")), "{shown}");

            let err = url_scheme(&format!("ftp://h/x?{key}=s3cret"), &["http"]).unwrap_err();
            let err = err.to_string();
            assert!(!err.contains("s3cret") && err.contains(&format!("{key}=***")), "{err}");
        }
    }

    mod properties {
        use std::fmt::Write as _;

        use proptest::{collection::vec, option, prelude::*, sample::select};

        use super::*;

        /// Every secret generated below starts with this, and nothing else
        /// generated can hold it (the other parts are lower case), so its
        /// absence from the output is the absence of every secret.
        const MARK: &str = "ZQX";

        /// A secret: [`MARK`] and then characters that may appear in a
        /// password or a parameter value, URL delimiters included.
        fn secret() -> impl Strategy<Value = String> {
            "[A-Z0-9:@/?%=+._~!$'()*,;-]{0,12}".prop_map(|rest| format!("{MARK}{rest}"))
        }

        /// A query key holding a word of [`SECRET_QUERY_KEYS`], each letter
        /// in either case, with text around it and maybe one letter of it
        /// percent-encoded.
        fn secret_key() -> impl Strategy<Value = String> {
            let word = select(SECRET_QUERY_KEYS.to_vec());
            let shape = (vec(any::<bool>(), 10), option::of(0..10_usize));
            (word, "[a-z_-]{0,4}", "[a-z_.-]{0,4}", shape).prop_map(
                |(word, before, after, (upper, encoded))| {
                    let mut out = before;
                    for ((i, c), upper) in word.chars().enumerate().zip(upper) {
                        let c = if upper { c.to_ascii_uppercase() } else { c };
                        if encoded == Some(i) {
                            let _ = write!(out, "%{:02X}", u32::from(c));
                        } else {
                            out.push(c);
                        }
                    }
                    out + &after
                },
            )
        }

        /// A query parameter, `key=value`, and its value when the key is
        /// secret. A plain key holds no secret word and has a lower case value.
        fn pair() -> impl Strategy<Value = (String, Option<String>)> {
            let plain = (select(vec!["v", "page", "team", "lang", "id", "q"]), "[a-z0-9]{0,6}")
                .prop_map(|(key, value)| (format!("{key}={value}"), None));
            let secret = (secret_key(), secret()).prop_map(|(k, v)| (format!("{k}={v}"), Some(v)));
            prop_oneof![plain, secret]
        }

        /// The parts of a generated URL.
        struct Parts {
            scheme: String,
            userinfo: Option<(String, Option<String>)>,
            host: String,
            port: Option<u32>,
            path: String,
            pairs: Vec<(String, Option<String>)>,
            fragment: Option<String>,
        }

        /// The URL `parts` spell, and the secrets it holds.
        fn assemble(parts: Parts) -> (String, Vec<String>) {
            let Parts { scheme, userinfo, host, port, path, pairs, fragment } = parts;
            let mut secrets = Vec::new();
            let mut url = format!("{scheme}://");
            if let Some((user, password)) = userinfo {
                url.push_str(&user);
                if let Some(password) = password {
                    let _ = write!(url, ":{password}");
                    secrets.push(password);
                }
                url.push('@');
            }
            url.push_str(&host);
            if let Some(port) = port {
                let _ = write!(url, ":{port}");
            }
            url.push_str(&path);
            let mut separator = '?';
            for (pair, secret) in pairs {
                let _ = write!(url, "{separator}{pair}");
                separator = '&';
                secrets.extend(secret);
            }
            if let Some(fragment) = fragment {
                let _ = write!(url, "#{fragment}");
            }
            (url, secrets)
        }

        /// A URL built from parts, and the secrets it holds.
        fn url_with_secrets() -> impl Strategy<Value = (String, Vec<String>)> {
            (
                "[a-z][a-z0-9+.-]{0,8}",
                option::of(("[a-z0-9._-]{0,8}", option::of(secret()))),
                "[a-z0-9.-]{1,12}",
                option::of(1..=65535_u32),
                "(/[a-z0-9._-]{0,6}){0,3}",
                vec(pair(), 0..5),
                option::of("[a-z0-9]{0,6}"),
            )
                .prop_map(|(scheme, userinfo, host, port, path, pairs, fragment)| {
                    assemble(Parts { scheme, userinfo, host, port, path, pairs, fragment })
                })
        }

        proptest! {
            #[test]
            fn no_password_or_secret_parameter_survives_redaction(
                (url, secrets) in url_with_secrets(),
            ) {
                let shown = redact_url(&url);
                prop_assert!(!shown.contains(MARK), "{} shown as {}", url, shown);
                for secret in &secrets {
                    prop_assert!(!shown.contains(secret.as_str()), "{} shown as {}", url, shown);
                }
            }

            #[test]
            fn any_text_redacts_to_stars_or_keeps_its_scheme(
                text in prop_oneof![any::<String>(), "[a-z+.-]{0,6}://\\PC{0,40}"],
            ) {
                let shown = redact_url(&text);
                if shown != "***" {
                    let scheme = text.split_once("://").map(|(scheme, _)| scheme);
                    prop_assert!(
                        scheme.is_some_and(|scheme| shown.starts_with(&format!("{scheme}://"))),
                        "{:?} shown as {:?}", text, shown
                    );
                }
            }
        }
    }
}
