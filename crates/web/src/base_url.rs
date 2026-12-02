//! The public URL valycheck is reached at behind a proxy, parsed once.

use std::fmt;
use std::str::FromStr;
use std::sync::Arc;

/// An absolute `http` or `https` URL with a host, without a trailing slash,
/// such as `https://status.example.com`: what valycheck is reached at behind
/// a proxy.
///
/// Push URLs are shown under it, and form posts from its origin pass the
/// CSRF check. Parsing refuses anything else, so a value without a scheme
/// fails at startup instead of refusing every form post.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BaseUrl {
    url: Arc<str>,
    /// The `scheme://authority` part of `url`, which an `Origin` header
    /// is compared with.
    origin: Arc<str>,
}

impl BaseUrl {
    /// The URL, without a trailing slash.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.url
    }

    /// The `scheme://authority` part, as browsers send it in `Origin`.
    pub(crate) fn origin(&self) -> &str {
        &self.origin
    }
}

impl fmt::Display for BaseUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.url)
    }
}

impl FromStr for BaseUrl {
    type Err = InvalidBaseUrl;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let url = value.trim_end_matches('/');
        if url.contains(|c: char| c.is_whitespace() || c == '?' || c == '#') {
            return Err(InvalidBaseUrl);
        }
        let (scheme, rest) = url.split_once("://").ok_or(InvalidBaseUrl)?;
        if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")) {
            return Err(InvalidBaseUrl);
        }
        let authority = rest.split('/').next().unwrap_or_default();
        if authority.is_empty() || authority.contains('@') {
            return Err(InvalidBaseUrl);
        }
        let origin = url
            .get(..scheme.len().saturating_add(3).saturating_add(authority.len()))
            .ok_or(InvalidBaseUrl)?;
        Ok(Self { url: url.into(), origin: origin.into() })
    }
}

/// A base URL that is not an absolute `http` or `https` URL with a host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidBaseUrl;

impl fmt::Display for InvalidBaseUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(
            "VALYCHECK_BASE_URL must be an absolute http or https URL with a host, \
             such as https://status.example.com",
        )
    }
}

impl std::error::Error for InvalidBaseUrl {}

#[cfg(test)]
mod tests {
    use super::{BaseUrl, InvalidBaseUrl};

    #[test]
    fn parses_http_and_https_urls_and_keeps_their_origin() {
        for (value, url, origin) in [
            (
                "https://status.example.com",
                "https://status.example.com",
                "https://status.example.com",
            ),
            (
                "https://status.example/valycheck/",
                "https://status.example/valycheck",
                "https://status.example",
            ),
            ("http://127.0.0.1:3001", "http://127.0.0.1:3001", "http://127.0.0.1:3001"),
        ] {
            let parsed: BaseUrl = value.parse().unwrap();
            assert_eq!((parsed.as_str(), parsed.origin()), (url, origin), "{value}");
        }
    }

    #[test]
    fn refuses_anything_but_an_absolute_http_url() {
        for value in [
            "status.example.com",
            "",
            "https://",
            "https:///path",
            "ftp://status.example.com",
            "https://user@status.example.com",
            "https://status.example.com/?a=b",
            "https://status example.com",
        ] {
            assert_eq!(value.parse::<BaseUrl>(), Err(InvalidBaseUrl), "{value}");
        }
        assert!(InvalidBaseUrl.to_string().contains("VALYCHECK_BASE_URL"));
    }
}
