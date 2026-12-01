//! The email receiver: SMTP through lettre.
//!
//! Every email receiver sends through one SMTP server, the `[smtp]` table
//! ([`Smtp`]): host, port, TLS mode, sender and optional login. The
//! password may sit in the table (`password`) or, so that the TOML holds no
//! secret, in an environment variable named by `password_env`, read once
//! when the [`Mailer`] is built. [`EmailNotifier`] is the dispatcher's
//! [`Notifier`] for the email receivers: it renders a notification with the
//! receiver's templates and sends it as `multipart/alternative` (plain text
//! and HTML). A send that fails, from a refused connection to a rejected
//! recipient, is an error the dispatcher records in the send history. A
//! send has one deadline for the whole SMTP transaction, `timeout` in the
//! table ([`DEFAULT_SMTP_TIMEOUT`] when unset).

use std::collections::BTreeMap;
use std::fmt;
use std::time::Duration;

use lettre::message::{Mailbox, MultiPart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use serde::Deserialize;
use valycheck_core::Interval;

use crate::{Alerting, Context, EmailMessage, EmailReceiver, Notification, Notifier, Receiver};

/// How long one SMTP send may take, from connecting to the server's answer
/// to the message, when `[smtp]` sets no `timeout`.
pub const DEFAULT_SMTP_TIMEOUT: Duration = Duration::from_secs(30);

/// The `[smtp]` table: the server every email receiver sends through.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "SmtpDef")]
pub struct Smtp {
    /// The server's host name, also the name its TLS certificate is checked
    /// against.
    pub host: String,
    /// The port; by default 587 with STARTTLS, 465 with TLS and 25 without.
    pub port: u16,
    /// How the connection is secured.
    pub tls: SmtpTls,
    /// The sender, as `addr@example.com` or `Name <addr@example.com>`.
    pub from: Mailbox,
    /// The login, if the server wants one.
    pub auth: Option<SmtpAuth>,
    /// How long one send may take, the whole SMTP transaction;
    /// [`DEFAULT_SMTP_TIMEOUT`] when unset.
    pub timeout: Duration,
}

/// How the SMTP connection is secured.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SmtpTls {
    /// Plain text upgraded with STARTTLS, which the server must offer.
    #[default]
    Starttls,
    /// TLS from the start (SMTPS).
    Tls,
    /// Plain text throughout, for a trusted local relay.
    None,
}

impl SmtpTls {
    const fn default_port(self) -> u16 {
        match self {
            Self::Starttls => 587,
            Self::Tls => 465,
            Self::None => 25,
        }
    }
}

/// An SMTP login.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmtpAuth {
    /// The user name.
    pub username: String,
    /// Where the password comes from.
    pub password: Password,
}

/// Where an SMTP password comes from.
#[derive(Clone, PartialEq, Eq)]
pub enum Password {
    /// Written in the config (`password`).
    Inline(String),
    /// Read from the environment variable of this name (`password_env`)
    /// when the [`Mailer`] is built.
    Env(String),
}

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Inline(_) => f.write_str("Inline(<redacted>)"),
            Self::Env(name) => f.debug_tuple("Env").field(name).finish(),
        }
    }
}

/// The `[smtp]` table as written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SmtpDef {
    host: String,
    port: Option<u16>,
    #[serde(default)]
    tls: SmtpTls,
    from: String,
    username: Option<String>,
    password: Option<String>,
    password_env: Option<String>,
    timeout: Option<Interval>,
}

impl TryFrom<SmtpDef> for Smtp {
    type Error = String;

    fn try_from(def: SmtpDef) -> Result<Self, Self::Error> {
        if def.host.trim().is_empty() || def.host.chars().any(char::is_whitespace) {
            return Err(format!("smtp: invalid host `{}`", def.host));
        }
        let from = def
            .from
            .parse::<Mailbox>()
            .map_err(|e| format!("smtp: `from` `{}` is not an email address: {e}", def.from))?;
        let password = match (def.password, def.password_env) {
            (Some(_), Some(_)) => {
                return Err("smtp: set one of `password` and `password_env`, not both".to_owned());
            }
            (Some(password), None) => Some(Password::Inline(password)),
            (None, Some(name)) if name.trim().is_empty() => {
                return Err("smtp: `password_env` must not be blank".to_owned());
            }
            (None, Some(name)) => Some(Password::Env(name)),
            (None, None) => None,
        };
        let auth = match (def.username, password) {
            (Some(username), Some(password)) => Some(SmtpAuth { username, password }),
            (None, None) => None,
            (Some(_), None) => {
                return Err("smtp: `username` needs `password` or `password_env`".to_owned());
            }
            (None, Some(_)) => return Err("smtp: a password needs a `username`".to_owned()),
        };
        let port = def.port.unwrap_or_else(|| def.tls.default_port());
        let timeout = def.timeout.map_or(DEFAULT_SMTP_TIMEOUT, Interval::as_duration);
        Ok(Self { host: def.host, port, tls: def.tls, from, auth, timeout })
    }
}

/// An SMTP client for one server and sender.
#[derive(Clone)]
pub struct Mailer {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
    server: String,
    timeout: Duration,
}

impl fmt::Debug for Mailer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Mailer")
            .field("server", &self.server)
            .field("from", &self.from)
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

impl Mailer {
    /// A client for `smtp`, reading a `password_env` password from the
    /// environment now. No connection is made until the first send; each
    /// send opens its own.
    ///
    /// # Errors
    ///
    /// When the password's environment variable is not set, or the TLS
    /// configuration cannot be built.
    pub fn new(smtp: &Smtp) -> Result<Self, String> {
        Self::with_env(smtp, |name| std::env::var(name).ok())
    }

    /// [`Mailer::new`] with `env` in place of the process environment.
    fn with_env(smtp: &Smtp, env: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let tls =
            || TlsParameters::new(smtp.host.clone()).map_err(|e| format!("smtp: TLS setup: {e}"));
        let tls = match smtp.tls {
            SmtpTls::Starttls => Tls::Required(tls()?),
            SmtpTls::Tls => Tls::Wrapper(tls()?),
            SmtpTls::None => Tls::None,
        };
        let mut transport = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&smtp.host)
            .port(smtp.port)
            .tls(tls);
        if let Some(auth) = &smtp.auth {
            let password = match &auth.password {
                Password::Inline(password) => password.clone(),
                Password::Env(name) => env(name).ok_or_else(|| {
                    format!("smtp: environment variable `{name}` (password_env) is not set")
                })?,
            };
            transport = transport.credentials(Credentials::new(auth.username.clone(), password));
        }
        Ok(Self {
            transport: transport.build(),
            from: smtp.from.clone(),
            server: format!("{}:{}", smtp.host, smtp.port),
            timeout: smtp.timeout,
        })
    }

    /// Sends `message` to `to`.
    ///
    /// # Errors
    ///
    /// An invalid recipient, or the SMTP error: a connection that fails, a
    /// login or recipient the server rejects, or a send that takes longer
    /// than the `[smtp]` `timeout`.
    pub async fn send(&self, to: &[String], message: &EmailMessage) -> Result<(), String> {
        let mut builder = Message::builder().from(self.from.clone()).subject(&message.subject);
        for address in to {
            let mailbox = address
                .parse::<Mailbox>()
                .map_err(|e| format!("`{address}` is not an email address: {e}"))?;
            builder = builder.to(mailbox);
        }
        let parts = MultiPart::alternative_plain_html(message.body.clone(), message.html.clone());
        let email = builder.multipart(parts).map_err(|e| format!("cannot build the email: {e}"))?;
        let server = &self.server;
        match tokio::time::timeout(self.timeout, self.transport.send(email)).await {
            Ok(Ok(_)) => Ok(()),
            Ok(Err(e)) => Err(format!("SMTP {server}: {e}")),
            Err(_) => Err(format!("SMTP {server}: timed out after {:?}", self.timeout)),
        }
    }
}

/// The [`Notifier`] for email receivers: one [`Mailer`] for all of them.
#[derive(Debug, Clone)]
pub struct EmailNotifier {
    mailer: Mailer,
    receivers: BTreeMap<String, EmailReceiver>,
    external_url: String,
}

impl EmailNotifier {
    /// Sends for the email receivers of `alerting` through `mailer`, with
    /// `external_url` (`VALYCHECK_BASE_URL`) for links.
    #[must_use]
    pub fn new(mailer: Mailer, alerting: &Alerting, external_url: impl Into<String>) -> Self {
        let receivers = alerting
            .receivers()
            .iter()
            .filter_map(|(name, receiver)| match receiver {
                Receiver::Email(email) => Some((name.clone(), email.clone())),
                _ => None,
            })
            .collect();
        Self { mailer, receivers, external_url: external_url.into() }
    }
}

impl Notifier for EmailNotifier {
    async fn notify(&self, notification: &Notification) -> Result<(), String> {
        let name = &notification.receiver;
        let receiver =
            self.receivers.get(name).ok_or_else(|| format!("`{name}` is not an email receiver"))?;
        let message = receiver.render(&Context::new(notification, &self.external_url))?;
        self.mailer.send(&receiver.to, &message).await
    }
}

#[cfg(test)]
mod tests;
