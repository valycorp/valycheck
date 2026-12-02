use std::{collections::BTreeMap, fmt};

use serde::{Deserialize, Serialize};

use super::{TlsPolicy, default_timeout, redact::header_names, redact_url};
use crate::{Assertion, Interval};

/// An HTTP(S) request whose response must meet every assertion.
///
/// The URL may carry a credential, so [`fmt::Debug`] shows it as
/// [`redact_url`] does. Header values often carry one too (`Authorization`),
/// so [`fmt::Debug`] shows only their names.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HttpCheck {
    /// The URL to request.
    pub url: String,
    /// The request method; `GET` when left out.
    #[serde(default)]
    pub method: Method,
    /// Extra request headers.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    /// How long to wait for the response; 10 seconds when left out.
    #[serde(default = "default_timeout")]
    pub timeout: Interval,
    /// Whether to verify the server's certificate; verified when left out.
    #[serde(default)]
    pub tls: TlsPolicy,
    /// Which redirects to follow; those on the URL's own host when left out.
    #[serde(default)]
    pub follow_redirects: FollowRedirects,
    /// The conditions the response must meet, all of them, written `assert`.
    #[serde(rename = "assert", default, skip_serializing_if = "Vec::is_empty")]
    pub assertions: Vec<Assertion>,
}

impl HttpCheck {
    /// The timeout of a check that does not set one: 10 seconds.
    pub const DEFAULT_TIMEOUT: Interval = super::DEFAULT_TIMEOUT;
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
    use crate::check::{Check, parse_check};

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
}
