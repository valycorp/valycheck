//! Receiver configuration: where a route sends its alerts.

use std::fmt;

use lettre::Address;
use serde::Deserialize;
use valycheck_core::Interval;

use crate::email::is_loopback;
use crate::{BasicAuth, Headers, Retries, Template};

/// A `[[receiver]]` table: a name routes refer to, and the receiver.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "ReceiverDef")]
pub struct NamedReceiver {
    pub(crate) name: String,
    pub(crate) receiver: Receiver,
}

impl NamedReceiver {
    /// The name routes refer to; never blank.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Where alerts go.
    #[must_use]
    pub const fn receiver(&self) -> &Receiver {
        &self.receiver
    }
}

/// Where alerts go: one provider, configured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Receiver {
    /// Mail over SMTP.
    Email(EmailReceiver),
    /// An HTTP POST of Alertmanager's webhook JSON.
    Webhook(WebhookReceiver),
    /// An external Alertmanager, which takes over routing.
    Alertmanager(AlertmanagerReceiver),
}

/// Mail to fixed recipients, each a bare address, through the `[smtp]` server.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "EmailDef")]
pub struct EmailReceiver {
    to: Vec<Address>,
    subject: Option<Template>,
    body: Option<Template>,
    html: Option<Template>,
}

impl EmailReceiver {
    /// The recipients; at least one.
    #[must_use]
    pub fn to(&self) -> &[Address] {
        &self.to
    }

    /// The subject template; [`DEFAULT_EMAIL_SUBJECT`](crate::DEFAULT_EMAIL_SUBJECT) when unset.
    #[must_use]
    pub const fn subject(&self) -> Option<&Template> {
        self.subject.as_ref()
    }

    /// The body template; [`DEFAULT_EMAIL_BODY`](crate::DEFAULT_EMAIL_BODY) when unset.
    #[must_use]
    pub const fn body(&self) -> Option<&Template> {
        self.body.as_ref()
    }

    /// The HTML body template; [`DEFAULT_EMAIL_HTML`](crate::DEFAULT_EMAIL_HTML) when unset.
    #[must_use]
    pub const fn html(&self) -> Option<&Template> {
        self.html.as_ref()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EmailDef {
    to: Vec<String>,
    subject: Option<Template>,
    body: Option<Template>,
    html: Option<Template>,
}

impl TryFrom<EmailDef> for EmailReceiver {
    type Error = String;

    fn try_from(def: EmailDef) -> Result<Self, Self::Error> {
        if def.to.is_empty() {
            return Err("email needs at least one address in `to`".to_owned());
        }
        let to = def
            .to
            .iter()
            .map(|address| {
                address
                    .parse::<Address>()
                    .map_err(|_| format!("`{address}` is not an email address"))
            })
            .collect::<Result<_, _>>()?;
        Ok(Self { to, subject: def.subject, body: def.body, html: def.html })
    }
}

/// An Alertmanager-compatible webhook; `basic_auth` over `http://` only to a loopback host.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "WebhookDef")]
pub struct WebhookReceiver {
    /// Where the body is posted.
    pub url: HttpUrl,
    /// The body template; Alertmanager's webhook JSON when unset.
    pub body: Option<Template>,
    /// Extra request headers.
    #[serde(default)]
    pub headers: Headers,
    /// HTTP basic authentication.
    pub basic_auth: Option<BasicAuth>,
    /// How long one attempt may take; 10s when unset.
    pub timeout: Option<Interval>,
    /// How many times a failed send is tried again.
    #[serde(default)]
    pub retries: Retries,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WebhookDef {
    url: HttpUrl,
    body: Option<Template>,
    #[serde(default)]
    headers: Headers,
    basic_auth: Option<BasicAuth>,
    timeout: Option<Interval>,
    #[serde(default)]
    retries: Retries,
}

impl TryFrom<WebhookDef> for WebhookReceiver {
    type Error = String;

    fn try_from(def: WebhookDef) -> Result<Self, Self::Error> {
        if def.basic_auth.is_some() {
            // Parsed when the URL loaded, so this does not fail.
            let parsed = reqwest::Url::parse(def.url.as_str()).map_err(|e| e.to_string())?;
            let host = parsed.host_str().unwrap_or_default();
            if parsed.scheme() == "http" && !is_loopback(host) {
                return Err(format!(
                    "webhook: `basic_auth` with an `http://` `url` would send the password in \
                     clear text to `{host}`; use an `https://` url, or a receiver on localhost"
                ));
            }
        }
        Ok(Self {
            url: def.url,
            body: def.body,
            headers: def.headers,
            basic_auth: def.basic_auth,
            timeout: def.timeout,
            retries: def.retries,
        })
    }
}

/// An external Alertmanager.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AlertmanagerReceiver {
    /// Base URL; alerts go to `{url}/api/v2/alerts`, so it has no query or fragment.
    #[serde(deserialize_with = "base_url")]
    pub url: HttpUrl,
    /// How long after a send a firing alert ends unless sent again (`endsAt`); 5h when unset.
    pub ends_after: Option<Interval>,
    /// How long one attempt may take; 10s when unset.
    pub timeout: Option<Interval>,
    /// How many times a failed send is tried again.
    #[serde(default)]
    pub retries: Retries,
}

/// An `http(s)://` URL with a host the HTTP client parses; `Debug` shows only scheme and host.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct HttpUrl(String);

impl HttpUrl {
    /// The URL as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn scheme_and_host(url: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default();
    Some((scheme, host))
}

impl HttpUrl {
    /// The scheme and host (with port), without anything that may hold a token.
    #[must_use = "the origin is returned; the URL is not changed"]
    pub fn origin(&self) -> String {
        let (scheme, host) = scheme_and_host(&self.0).unwrap_or_default();
        format!("{scheme}://{host}")
    }
}

impl fmt::Debug for HttpUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("HttpUrl").field(&format_args!("{}", self.origin())).finish()
    }
}

impl TryFrom<String> for HttpUrl {
    type Error = HttpUrlError;

    fn try_from(url: String) -> Result<Self, Self::Error> {
        let Some((scheme, host)) = scheme_and_host(&url) else {
            return Err(HttpUrlError::NotAUrl);
        };
        if !matches!(scheme, "http" | "https") {
            return Err(if is_scheme(scheme) {
                HttpUrlError::Scheme(scheme.to_owned())
            } else {
                HttpUrlError::NotAUrl
            });
        }
        if host.is_empty() {
            return Err(HttpUrlError::NoHost);
        }
        if url.chars().any(char::is_whitespace) {
            return Err(HttpUrlError::Whitespace);
        }
        // The client's own parse; its error texts never quote the URL.
        reqwest::Url::parse(&url).map_err(|e| HttpUrlError::Unparsable(e.to_string()))?;
        Ok(Self(url))
    }
}

/// Whether `scheme` has RFC 3986 syntax; anything else may be part of a secret.
fn is_scheme(scheme: &str) -> bool {
    let mut chars = scheme.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// Why a string is not an [`HttpUrl`]; shows at most a well-formed scheme of the input.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum HttpUrlError {
    /// Not of the shape `scheme://host`.
    NotAUrl,
    /// A scheme other than `http` or `https`.
    Scheme(String),
    /// Nothing between `://` and the path, or only `user:pass@`.
    NoHost,
    /// The URL contains whitespace.
    Whitespace,
    /// The HTTP client cannot parse the URL; why.
    Unparsable(String),
}

impl fmt::Display for HttpUrlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAUrl => f.write_str("invalid URL: expected http:// or https:// and a host"),
            Self::Scheme(scheme) => {
                write!(f, "invalid URL scheme `{scheme}`: expected http:// or https://")
            }
            Self::NoHost => f.write_str("invalid URL: no host after the scheme"),
            Self::Whitespace => f.write_str("invalid URL: it contains whitespace"),
            Self::Unparsable(why) => write!(f, "invalid URL: {why}"),
        }
    }
}

impl std::error::Error for HttpUrlError {}

/// An [`HttpUrl`] with no query or fragment; the error hides the URL, which may hold a token.
fn base_url<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<HttpUrl, D::Error> {
    let url = HttpUrl::deserialize(deserializer)?;
    if url.as_str().contains(['?', '#']) {
        return Err(serde::de::Error::custom(
            "alertmanager `url` must be a base URL without a query or fragment, since `/api/v2/alerts` is appended to it",
        ));
    }
    Ok(url)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReceiverDef {
    name: String,
    email: Option<EmailReceiver>,
    webhook: Option<WebhookReceiver>,
    alertmanager: Option<AlertmanagerReceiver>,
}

impl TryFrom<ReceiverDef> for NamedReceiver {
    type Error = String;

    fn try_from(def: ReceiverDef) -> Result<Self, Self::Error> {
        let name = def.name;
        if name.trim().is_empty() {
            return Err("receiver name must not be blank".to_owned());
        }
        let mut kinds = [
            def.email.map(Receiver::Email),
            def.webhook.map(Receiver::Webhook),
            def.alertmanager.map(Receiver::Alertmanager),
        ]
        .into_iter()
        .flatten();
        let (Some(receiver), None) = (kinds.next(), kinds.next()) else {
            return Err(format!(
                "receiver `{name}` must set exactly one of `email`, `webhook` or `alertmanager`"
            ));
        };
        Ok(Self { name, receiver })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{parse, receivers};

    #[test]
    fn every_receiver_kind_parses() {
        let receivers = receivers(
            r#"
[[receiver]]
name = "mail"
email = { to = ["ops@example.com", "dev@example.com"] }

[[receiver]]
name = "hook"
webhook = { url = "https://hooks.example.com/alerts" }

[[receiver]]
name = "am"
alertmanager = { url = "http://alertmanager:9093" }
"#,
        )
        .unwrap();
        let kinds: Vec<_> = receivers.iter().map(|r| (r.name(), r.receiver())).collect();
        let [
            ("mail", Receiver::Email(mail)),
            ("hook", Receiver::Webhook(hook)),
            ("am", Receiver::Alertmanager(am)),
        ] = kinds.as_slice()
        else {
            panic!("{kinds:?}");
        };
        let to: Vec<String> = mail.to().iter().map(ToString::to_string).collect();
        assert_eq!(to, ["ops@example.com", "dev@example.com"]);
        assert_eq!(hook.url.as_str(), "https://hooks.example.com/alerts");
        assert_eq!(am.url.as_str(), "http://alertmanager:9093");
    }

    #[test]
    fn bad_receivers_are_rejected_with_a_useful_error() {
        for (toml, needle) in [
            ("name = \"x\"", "exactly one of"),
            (
                "name = \"x\"\nemail = { to = [\"a@b\"] }\nwebhook = { url = \"http://h\" }",
                "exactly one of",
            ),
            ("name = \" \"\nemail = { to = [\"a@b\"] }", "must not be blank"),
            ("name = \"x\"\nemail = { to = [] }", "at least one address"),
            ("name = \"x\"\nemail = { to = [\"ops\"] }", "`ops` is not an email address"),
            ("name = \"x\"\nemail = { to = [\"a@b\"], cc = [] }", "unknown field `cc`"),
            ("name = \"x\"\nwebhook = { url = \"ftp://h\" }", "invalid URL scheme `ftp`"),
            ("name = \"x\"\nwebhook = { url = \"https:///path\" }", "no host"),
            ("name = \"x\"\nwebhook = { url = \"https://user:pw@/path\" }", "no host"),
            ("name = \"x\"\nwebhook = { url = \"https://h/a b\" }", "contains whitespace"),
            ("name = \"x\"\nwebhook = { url = \"hooks.example.com\" }", "invalid URL"),
            ("name = \"x\"\nslack = { url = \"https://h\" }", "unknown field `slack`"),
        ] {
            let err = receivers(&format!("[[receiver]]\n{toml}")).unwrap_err();
            assert!(err.contains(needle), "{toml}: {err}");
        }
    }

    #[test]
    fn basic_auth_over_http_is_refused_unless_the_receiver_is_local() {
        let hook = |url: &str| {
            parse(&format!(
                "[[receiver]]\nname = \"h\"\nwebhook = {{ url = \"{url}\", \
                 basic_auth = {{ username = \"u\", password = \"hunter2\" }} }}"
            ))
        };
        for remote in [
            "http://hooks.example.com/T0K3N",
            "http://10.0.0.1:8080/hook",
            "http://localhost.example.com/hook",
            "http://[::2]/hook",
        ] {
            let err = hook(remote).unwrap_err();
            assert!(
                err.contains(
                    "`basic_auth` with an `http://` `url` would send the password in clear text"
                ),
                "{remote}: {err}"
            );
        }
        assert!(hook("http://hooks.example.com/x").unwrap_err().contains("`hooks.example.com`"));
        for local in [
            "http://localhost/hook",
            "http://LOCALHOST:8080/hook",
            "http://127.0.0.1:9000/hook",
            "http://127.1.2.3/hook",
            "http://[::1]:8080/hook",
        ] {
            assert!(matches!(hook(local), Ok(Receiver::Webhook(_))), "{local}");
        }
        hook("https://hooks.example.com/hook").unwrap();
        parse("[[receiver]]\nname = \"h\"\nwebhook = { url = \"http://hooks.example.com\" }")
            .unwrap();
    }

    #[test]
    fn a_rejected_url_is_not_echoed_in_the_error() {
        for url in [
            "https://bot:hunter2@/T0K3N?key=s3cret#frag",
            "https://bot:hunter2@hooks.example.com/T0K3N?key=s3cret#frag x",
            "bot:hunter2@ftp://hooks.example.com/T0K3N?key=s3cret",
            "ftp://bot:hunter2@hooks.example.com/T0K3N?key=s3cret#frag",
        ] {
            let message = HttpUrl::try_from(url.to_owned()).unwrap_err().to_string();
            for secret in ["bot", "hunter2", "T0K3N", "s3cret", "frag"] {
                assert!(!message.contains(secret), "{secret} in {message}");
            }
        }
        assert_eq!(
            HttpUrl::try_from("ftp://h".to_owned()),
            Err(HttpUrlError::Scheme("ftp".to_owned()))
        );
    }

    #[test]
    fn a_url_the_http_client_cannot_parse_is_rejected_as_it_loads() {
        for (url, needle) in [
            ("https://hooks.example.com:99999/T0K3N", "invalid port number"),
            ("http://[::1/T0K3N", "invalid IPv6 address"),
            ("http://exa|mple.com/T0K3N", "invalid international domain name"),
            ("http://bot:hunter2@:8080/T0K3N?key=s3cret", "empty host"),
        ] {
            let message = HttpUrl::try_from(url.to_owned()).unwrap_err().to_string();
            assert!(message.contains(needle), "{url}: {message}");
            for secret in ["bot", "hunter2", "T0K3N", "s3cret"] {
                assert!(!message.contains(secret), "{secret} in {message}");
            }
        }
        let err = parse("[[receiver]]\nname = \"h\"\nwebhook = { url = \"http://[::1/hook\" }")
            .unwrap_err();
        assert!(err.contains("invalid URL: invalid IPv6 address"), "{err}");
    }

    #[test]
    fn debug_shows_a_urls_scheme_and_host_only() {
        let url = "https://bot:hunter2@hooks.example.com:8443/T0K3N/x?key=s3cret#frag";
        let [hook] =
            receivers(&format!("[[receiver]]\nname = \"h\"\nwebhook = {{ url = \"{url}\" }}"))
                .unwrap()
                .try_into()
                .unwrap();
        let Receiver::Webhook(webhook) = hook.receiver() else { panic!("{hook:?}") };
        assert_eq!(webhook.url.as_str(), url);
        assert_eq!(format!("{:?}", webhook.url), "HttpUrl(https://hooks.example.com:8443)");
        let debug = format!("{hook:?}");
        for secret in ["bot", "hunter2", "T0K3N", "s3cret", "frag"] {
            assert!(!debug.contains(secret), "{secret} in {debug}");
        }
    }
}
