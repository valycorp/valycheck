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
use std::error::Error;
use std::fmt;
use std::net::IpAddr;
use std::time::Duration;

use lettre::message::{Mailbox, MultiPart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::{Address, AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use serde::Deserialize;
use valycheck_core::Interval;

use crate::{
    Alerting, Context, EmailMessage, EmailReceiver, Notification, Notifier, Receiver, Secret,
    SendError,
};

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
    /// Plain text throughout, for a trusted local relay. A login over it is
    /// accepted only for a loopback host (`localhost`, `127.0.0.0/8`,
    /// `::1`), so a password never crosses the network in clear text.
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Password {
    /// Written in the config (`password`).
    Inline(Secret),
    /// Read from the environment variable of this name (`password_env`)
    /// when the [`Mailer`] is built.
    Env(String),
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
            (Some(password), None) => Some(Password::Inline(Secret::new(password))),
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
        if auth.is_some() && def.tls == SmtpTls::None && !is_loopback(&def.host) {
            return Err(format!(
                "smtp: `tls = \"none\"` with `username` would send the password in clear text \
                 to `{}`; use `tls = \"starttls\"` or `\"tls\"`, or a relay on localhost",
                def.host
            ));
        }
        let port = def.port.unwrap_or_else(|| def.tls.default_port());
        let timeout = def.timeout.map_or(DEFAULT_SMTP_TIMEOUT, Interval::as_duration);
        Ok(Self { host: def.host, port, tls: def.tls, from, auth, timeout })
    }
}

/// Whether `host` names this machine: `localhost` or a loopback address,
/// IPv6 with or without brackets.
pub(crate) fn is_loopback(host: &str) -> bool {
    let bare = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')).unwrap_or(host);
    host.eq_ignore_ascii_case("localhost")
        || bare.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// Why a [`Mailer`] could not be built.
#[derive(Debug)]
#[non_exhaustive]
pub enum MailerError {
    /// The environment variable `password_env` names is not set.
    PasswordEnvUnset(String),
    /// The TLS configuration for the server could not be built. The message
    /// carries lettre's error, which is not returned again as the source.
    Tls(lettre::transport::smtp::Error),
}

impl fmt::Display for MailerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PasswordEnvUnset(name) => {
                write!(f, "smtp: environment variable `{name}` (password_env) is not set")
            }
            Self::Tls(e) => write!(f, "smtp: TLS setup: {e}"),
        }
    }
}

/// No variant has a source: the binary prints these with `Display` only, so
/// [`MailerError::Tls`] keeps lettre's error in its message rather than
/// returning it again from `source`, where a chain-walking printer would
/// show it twice.
impl Error for MailerError {}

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
    /// [`MailerError::PasswordEnvUnset`] when the password's environment
    /// variable is not set, [`MailerError::Tls`] when the TLS configuration
    /// cannot be built.
    pub fn new(smtp: &Smtp) -> Result<Self, MailerError> {
        Self::with_env(smtp, |name| std::env::var(name).ok())
    }

    /// [`Mailer::new`] with `env` in place of the process environment.
    fn with_env(smtp: &Smtp, env: impl Fn(&str) -> Option<String>) -> Result<Self, MailerError> {
        let tls = || TlsParameters::new(smtp.host.clone()).map_err(MailerError::Tls);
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
                Password::Inline(password) => password.expose().to_owned(),
                Password::Env(name) => {
                    env(name).ok_or_else(|| MailerError::PasswordEnvUnset(name.clone()))?
                }
            };
            // lettre keeps this copy, and makes more per AUTH exchange,
            // without zeroizing them: accepted until lettre wipes its
            // credentials (plans/PLAN.md, 2026-12-02).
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
    /// [`SendError::Setup`] when the message cannot be built, otherwise the
    /// SMTP failure: [`SendError::Rejected`] for a login or recipient the
    /// server refuses, [`SendError::Timeout`] for a send that takes longer
    /// than the `[smtp]` `timeout`, [`SendError::Transport`] for a
    /// connection that fails.
    pub async fn send(&self, to: &[Address], message: &EmailMessage) -> Result<(), SendError> {
        let mut builder = Message::builder().from(self.from.clone()).subject(&message.subject);
        for address in to {
            builder = builder.to(Mailbox::new(None, address.clone()));
        }
        let parts = MultiPart::alternative_plain_html(message.body.clone(), message.html.clone());
        let email = builder
            .multipart(parts)
            .map_err(|e| SendError::Setup(format!("cannot build the email: {e}")))?;
        let server = &self.server;
        match tokio::time::timeout(self.timeout, self.transport.send(email)).await {
            Ok(Ok(_)) => Ok(()),
            Ok(Err(e)) => Err(smtp_failure(server, &e)),
            Err(_) => Err(SendError::Timeout(format!(
                "SMTP {server}: timed out after {:?}",
                self.timeout
            ))),
        }
    }
}

/// `e`, from the SMTP server at `server`, as a [`SendError`]: a reply
/// refusing the message is a rejection (transient for a 4xx reply), anything
/// else a failure to get one.
fn smtp_failure(server: &str, e: &lettre::transport::smtp::Error) -> SendError {
    let message = format!("SMTP {server}: {e}");
    if e.is_permanent() || e.is_transient() {
        SendError::Rejected { message, transient: e.is_transient() }
    } else if e.is_timeout() {
        SendError::Timeout(message)
    } else {
        SendError::Transport(message)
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
    async fn notify(&self, notification: &Notification) -> Result<(), SendError> {
        let name = &notification.receiver;
        let receiver =
            self.receivers.get(name).ok_or_else(|| SendError::UnknownReceiver(name.clone()))?;
        let message = receiver.render(&Context::new(notification, &self.external_url))?;
        self.mailer.send(receiver.to(), &message).await
    }
}

#[cfg(test)]
mod tests;
