use std::{collections::BTreeMap, fmt};

use serde::{Deserialize, Serialize};

use super::{
    TlsPolicy, default_timeout, header_rules, redact::header_names, redact_url, url_host,
    url_scheme,
};
use crate::{Assertion, Interval, RuleError};

/// An HTTP(S) request whose response must meet every assertion.
///
/// The URL may carry a credential, so [`fmt::Debug`] shows it as
/// [`redact_url`] does. Header values often carry one too (`Authorization`),
/// so [`fmt::Debug`] shows only their names.
///
/// The URL is set only through [`HttpCheck::new`] and the headers only
/// through [`HttpCheck::set_headers`], deserializing included, so the URL
/// is always `http://` or `https://` with a host, and every header can be
/// sent.
///
/// [`Serialize`] writes the URL and the headers in clear: that is the form the store keeps, and
/// it is the one use a check's serialization is for (see the decision on
/// [`redact_url`]).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "HttpDef", into = "HttpDef")]
pub struct HttpCheck {
    url: String,
    /// The request method; `GET` when left out.
    pub method: Method,
    headers: BTreeMap<String, String>,
    /// How long to wait for the response; 10 seconds when left out.
    pub timeout: Interval,
    /// Whether to verify the server's certificate; verified when left out.
    pub tls: TlsPolicy,
    /// Which redirects to follow; those on the URL's own host when left out.
    pub follow_redirects: FollowRedirects,
    /// The conditions the response must meet, all of them, written `assert`.
    pub assertions: Vec<Assertion>,
}

impl HttpCheck {
    /// The timeout of a check that does not set one: 10 seconds.
    pub const DEFAULT_TIMEOUT: Interval = super::DEFAULT_TIMEOUT;

    /// A `GET` of `url` with no extra headers and no assertions, the default
    /// timeout, a verified certificate and redirects followed on the URL's
    /// own host.
    ///
    /// # Errors
    ///
    /// `url` is not `http://` or `https://`, or names no host (shown as
    /// [`redact_url`] does).
    pub fn new(url: String) -> Result<Self, RuleError> {
        url_scheme(&url, &["http", "https"])?;
        url_host(&url)?;
        Ok(Self {
            url,
            method: Method::default(),
            headers: BTreeMap::new(),
            timeout: Self::DEFAULT_TIMEOUT,
            tls: TlsPolicy::default(),
            follow_redirects: FollowRedirects::default(),
            assertions: Vec::new(),
        })
    }

    /// The URL to request, `http://` or `https://`.
    #[must_use = "reading the URL has no effect on its own"]
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Extra request headers.
    #[must_use = "reading the headers has no effect on its own"]
    pub const fn headers(&self) -> &BTreeMap<String, String> {
        &self.headers
    }

    /// Replaces the extra request headers with `headers`.
    ///
    /// # Errors
    ///
    /// A header name is not an RFC 9110 token, or a value holds a control
    /// character other than tab (CR, LF and NUL among them). The error names
    /// the header, never its value. The headers are left as they were.
    pub fn set_headers(&mut self, headers: BTreeMap<String, String>) -> Result<(), RuleError> {
        header_rules(&headers)?;
        self.headers = headers;
        Ok(())
    }
}

/// An HTTP check as written.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct HttpDef {
    url: String,
    #[serde(default)]
    method: Method,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    headers: BTreeMap<String, String>,
    #[serde(default = "default_timeout")]
    timeout: Interval,
    #[serde(default)]
    tls: TlsPolicy,
    #[serde(default)]
    follow_redirects: FollowRedirects,
    #[serde(rename = "assert", default, skip_serializing_if = "Vec::is_empty")]
    assertions: Vec<Assertion>,
}

impl TryFrom<HttpDef> for HttpCheck {
    type Error = RuleError;

    fn try_from(def: HttpDef) -> Result<Self, Self::Error> {
        let HttpDef { url, method, headers, timeout, tls, follow_redirects, assertions } = def;
        let mut check =
            Self { method, timeout, tls, follow_redirects, assertions, ..Self::new(url)? };
        check.set_headers(headers)?;
        Ok(check)
    }
}

impl From<HttpCheck> for HttpDef {
    fn from(check: HttpCheck) -> Self {
        let HttpCheck { url, method, headers, timeout, tls, follow_redirects, assertions } = check;
        Self { url, method, headers, timeout, tls, follow_redirects, assertions }
    }
}

impl fmt::Debug for HttpCheck {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { url, method, headers, timeout, tls, follow_redirects, assertions } = self;
        f.debug_struct("HttpCheck")
            .field("url", &redact_url(url))
            .field("method", method)
            .field("headers", &header_names(headers))
            .field("timeout", timeout)
            .field("tls", tls)
            .field("follow_redirects", follow_redirects)
            .field("assertions", assertions)
            .finish()
    }
}

/// Which redirects an HTTP check follows, at most 10 of them and never from
/// `https` to `http`. A redirect it does not follow is the response the
/// assertions judge.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FollowRedirects {
    /// Only redirects to the host the check's URL names, on any port: the
    /// monitored server cannot steer the check, or its headers, elsewhere.
    #[default]
    SameHost,
    /// Redirects to any host too. The check's own headers are sent only
    /// while every hop stays on the URL's host.
    AnyHost,
}

/// An HTTP request method, written in capitals (`"GET"`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Method {
    /// `GET`.
    #[default]
    Get,
    /// `HEAD`.
    Head,
    /// `POST`.
    Post,
    /// `PUT`.
    Put,
    /// `PATCH`.
    Patch,
    /// `DELETE`.
    Delete,
    /// `OPTIONS`.
    Options,
}

#[cfg(test)]
mod tests {
    use super::FollowRedirects;
    use crate::check::{Check, parse_check, refused_check};

    #[test]
    fn http_debug_hides_header_values_and_the_url_password() {
        let with_headers = parse_check(
            r#"http = { url = "https://u:pw@h/health", headers = { Authorization = "Bearer s3cret" } }"#,
        );
        let Check::Http(http) = &with_headers else { panic!("not http") };
        let shown = format!("{http:?}");
        assert!(!shown.contains("s3cret") && !shown.contains(":pw@"), "{shown}");
        assert!(shown.contains(r#""Authorization": "***""#), "{shown}");
        assert!(shown.contains("https://u:***@h/health"), "{shown}");
    }

    #[test]
    fn http_redirects_stay_on_the_host_unless_opted_out() {
        let Check::Http(plain) = parse_check(r#"http = { url = "https://h/" }"#) else {
            panic!("not http")
        };
        assert_eq!(plain.follow_redirects, FollowRedirects::SameHost);
        let any = parse_check(r#"http = { url = "https://h/", follow_redirects = "any_host" }"#);
        let Check::Http(any) = any else { panic!("not http") };
        assert_eq!(any.follow_redirects, FollowRedirects::AnyHost);
        let bad = r#"http = { url = "https://h/", follow_redirects = "anywhere" }"#;
        assert!(toml::from_str::<Check>(bad).is_err());
    }

    #[test]
    fn http_debug_hides_query_tokens() {
        let http = parse_check(r#"http = { url = "https://h/health?api_key=s3cret&v=2" }"#);
        let shown = format!("{http:?}");
        assert!(!shown.contains("s3cret") && shown.contains("api_key=***&v=2"), "{shown}");
    }

    #[test]
    fn http_urls_need_an_http_scheme_and_hide_their_password_when_refused() {
        for url in ["ftp://h", "ws://h", "u", "ftp://u:s3cret@h/x"] {
            let err = refused_check(&format!(r#"http = {{ url = "{url}" }}"#));
            assert!(err.contains("must start with `http://` or `https://`"), "{url}: {err}");
            assert!(!err.contains("s3cret"), "{err}");
        }
        let err = refused_check(r#"http = { url = "ftp://u:s3cret@h/x" }"#);
        assert!(err.contains("URL `ftp://u:***@h/x`"), "{err}");
        let Check::Http(http) = parse_check(r#"http = { url = "http://h/" }"#) else {
            panic!("not http")
        };
        assert_eq!(http.url(), "http://h/");
    }
}
