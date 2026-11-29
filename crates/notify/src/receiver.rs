//! Receiver configuration: where a route sends its alerts.

use serde::Deserialize;
use valycheck_core::Interval;

use crate::{BasicAuth, Headers, Retries, Template};

/// A `[[receiver]]` table: a name routes refer to, and the receiver.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "ReceiverDef")]
pub struct NamedReceiver {
    /// The name routes refer to.
    pub name: String,
    /// Where alerts go.
    pub receiver: Receiver,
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

/// Mail to fixed recipients, through the SMTP server of the `[smtp]` table
/// (see [`Smtp`](crate::Smtp)).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmailReceiver {
    /// The recipients; at least one, each an address with an `@`.
    pub to: Vec<String>,
    /// The subject template; [`DEFAULT_EMAIL_SUBJECT`] when unset.
    ///
    /// [`DEFAULT_EMAIL_SUBJECT`]: crate::DEFAULT_EMAIL_SUBJECT
    pub subject: Option<Template>,
    /// The body template; [`DEFAULT_EMAIL_BODY`] when unset.
    ///
    /// [`DEFAULT_EMAIL_BODY`]: crate::DEFAULT_EMAIL_BODY
    pub body: Option<Template>,
    /// The HTML body template, rendered with HTML escaping;
    /// [`DEFAULT_EMAIL_HTML`] when unset.
    ///
    /// [`DEFAULT_EMAIL_HTML`]: crate::DEFAULT_EMAIL_HTML
    pub html: Option<Template>,
}

/// An Alertmanager-compatible webhook.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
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

/// An external Alertmanager.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AlertmanagerReceiver {
    /// Its base URL; alerts go to `{url}/api/v2/alerts`.
    pub url: HttpUrl,
    /// How long after a send a firing alert ends unless sent again
    /// (`endsAt`); 5h when unset. Keep it above the route's `repeat`, or
    /// Alertmanager resolves the alert between repeats.
    pub ends_after: Option<Interval>,
    /// How long one attempt may take; 10s when unset.
    pub timeout: Option<Interval>,
    /// How many times a failed send is tried again.
    #[serde(default)]
    pub retries: Retries,
}

/// An `http://` or `https://` URL with a host.
///
/// Only the shape is checked; the HTTP client parses it fully when it sends.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct HttpUrl(String);

impl HttpUrl {
    /// The URL as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for HttpUrl {
    type Error = String;

    fn try_from(url: String) -> Result<Self, Self::Error> {
        let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"));
        let host = rest.and_then(|r| r.split(['/', '?', '#']).next()).unwrap_or_default();
        if host.is_empty() || url.chars().any(char::is_whitespace) {
            return Err(format!("invalid URL `{url}`: expected http:// or https:// and a host"));
        }
        Ok(Self(url))
    }
}

/// A `[[receiver]]` table as written: a name and exactly one provider key.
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
        if let Receiver::Email(email) = &receiver {
            if email.to.is_empty() {
                return Err(format!("receiver `{name}`: email needs at least one address in `to`"));
            }
            if let Some(bad) = email.to.iter().find(|a| !is_address(a)) {
                return Err(format!("receiver `{name}`: `{bad}` is not an email address"));
            }
        }
        Ok(Self { name, receiver })
    }
}

/// A bare address (`local@domain`) the SMTP library accepts.
fn is_address(address: &str) -> bool {
    address.parse::<lettre::Address>().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Deserialize)]
    struct File {
        receiver: Vec<NamedReceiver>,
    }

    fn parse(toml: &str) -> Result<Vec<NamedReceiver>, String> {
        toml::from_str::<File>(toml).map(|f| f.receiver).map_err(|e| e.to_string())
    }

    #[test]
    fn every_receiver_kind_parses() {
        let receivers = parse(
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
        let kinds: Vec<_> = receivers.iter().map(|r| (r.name.as_str(), &r.receiver)).collect();
        let [
            ("mail", Receiver::Email(mail)),
            ("hook", Receiver::Webhook(hook)),
            ("am", Receiver::Alertmanager(am)),
        ] = kinds.as_slice()
        else {
            panic!("{kinds:?}");
        };
        assert_eq!(mail.to.len(), 2);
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
            ("name = \"x\"\nwebhook = { url = \"ftp://h\" }", "invalid URL `ftp://h`"),
            ("name = \"x\"\nwebhook = { url = \"https:///path\" }", "invalid URL"),
            ("name = \"x\"\nslack = { url = \"https://h\" }", "unknown field `slack`"),
        ] {
            let err = parse(&format!("[[receiver]]\n{toml}")).unwrap_err();
            assert!(err.contains(needle), "{toml}: {err}");
        }
    }
}
