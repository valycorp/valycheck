use serde::{Deserialize, Serialize};

use super::{Host, TlsPolicy, default_timeout};
use crate::{Interval, RuleError};

/// An SMTP server that greets with `220` and accepts `EHLO`, then `QUIT`.
///
/// With `tls = "starttls"` (the default) the server must offer `STARTTLS`,
/// and the check upgrades the connection and says `EHLO` again; with
/// `tls = "tls"` the connection is TLS from the start (SMTPS). Over TLS the
/// certificate is verified unless `certificate = "insecure"`, its expiry is
/// recorded, and `min_cert_days` fails the check when fewer days are left.
///
/// In TOML the [`SmtpSecurity`] fields (`tls`, `certificate`,
/// `min_cert_days`) sit beside the others.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "SmtpDef", into = "SmtpDef")]
pub struct SmtpCheck {
    /// The server's host name or IP address, also the name its certificate
    /// is checked against.
    pub host: Host,
    /// The port; by default 587 with STARTTLS, 465 with TLS and 25 without.
    pub port: Option<u16>,
    /// How the connection is secured and its certificate judged; STARTTLS
    /// with a verified certificate when left out.
    pub security: SmtpSecurity,
    /// How long the whole conversation may take; 10 seconds when left out.
    pub timeout: Interval,
}

impl SmtpCheck {
    /// The timeout of a check that does not set one: 10 seconds.
    pub const DEFAULT_TIMEOUT: Interval = super::DEFAULT_TIMEOUT;

    /// The port to connect to: `port`, or the default of the TLS mode.
    #[must_use = "reading the port has no effect on its own"]
    pub fn port(&self) -> u16 {
        self.port.unwrap_or_else(|| self.security.tls().default_port())
    }
}

/// How an SMTP check secures its connection and judges the server's
/// certificate.
///
/// It is built only through [`SmtpSecurity::new`] (or [`Default`]), so a
/// certificate expiry check always comes with TLS. With [`SmtpTls::None`]
/// there is no certificate, and `certificate` is not used.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SmtpSecurity {
    tls: SmtpTls,
    certificate: TlsPolicy,
    min_cert_days: Option<u16>,
}

impl SmtpSecurity {
    /// The connection secured as `tls` says, the certificate treated as
    /// `certificate` says and, when `min_cert_days` is set, required to stay
    /// valid for that many more days.
    ///
    /// # Errors
    ///
    /// `min_cert_days` is set but `tls` is [`SmtpTls::None`].
    pub fn new(
        tls: SmtpTls,
        certificate: TlsPolicy,
        min_cert_days: Option<u16>,
    ) -> Result<Self, RuleError> {
        if min_cert_days.is_some() && tls == SmtpTls::None {
            return Err(RuleError::new("a certificate expiry check (min_cert_days) needs TLS"));
        }
        Ok(Self { tls, certificate, min_cert_days })
    }

    /// How the connection is secured.
    #[must_use = "reading the TLS mode has no effect on its own"]
    pub const fn tls(self) -> SmtpTls {
        self.tls
    }

    /// Whether the server's certificate is verified.
    #[must_use = "reading the certificate policy has no effect on its own"]
    pub const fn certificate(self) -> TlsPolicy {
        self.certificate
    }

    /// The fewest days the certificate must still be valid for; `None` when
    /// that is not checked.
    #[must_use = "reading the expiry threshold has no effect on its own"]
    pub const fn min_cert_days(self) -> Option<u16> {
        self.min_cert_days
    }
}

/// How an SMTP check secures its connection.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SmtpTls {
    /// Plain text upgraded with `STARTTLS`, which the server must offer.
    #[default]
    Starttls,
    /// TLS from the start (SMTPS).
    Tls,
    /// Plain text throughout.
    None,
}

impl SmtpTls {
    /// The port of a check that does not set one: 587, 465 or 25.
    #[must_use = "reading the default port has no effect on its own"]
    pub const fn default_port(self) -> u16 {
        match self {
            Self::Starttls => 587,
            Self::Tls => 465,
            Self::None => 25,
        }
    }
}

/// An SMTP check as written: the security fields flat beside the rest.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SmtpDef {
    host: Host,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    port: Option<u16>,
    #[serde(default)]
    tls: SmtpTls,
    #[serde(default)]
    certificate: TlsPolicy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    min_cert_days: Option<u16>,
    #[serde(default = "default_timeout")]
    timeout: Interval,
}

impl TryFrom<SmtpDef> for SmtpCheck {
    type Error = RuleError;

    fn try_from(def: SmtpDef) -> Result<Self, Self::Error> {
        let SmtpDef { host, port, tls, certificate, min_cert_days, timeout } = def;
        let security = SmtpSecurity::new(tls, certificate, min_cert_days)?;
        Ok(Self { host, port, security, timeout })
    }
}

impl From<SmtpCheck> for SmtpDef {
    fn from(check: SmtpCheck) -> Self {
        let SmtpCheck { host, port, security, timeout } = check;
        let SmtpSecurity { tls, certificate, min_cert_days } = security;
        Self { host, port, tls, certificate, min_cert_days, timeout }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check::{Check, parse_check as check};

    #[test]
    fn smtp_checks_deserialize_with_their_defaults_and_round_trip() {
        let parsed = check(r#"smtp = { host = "mail.example.com" }"#);
        let Check::Smtp(smtp) = &parsed else { panic!("not smtp") };
        assert_eq!(smtp.security, SmtpSecurity::default());
        assert_eq!(smtp.security.tls(), SmtpTls::Starttls);
        assert_eq!(smtp.security.certificate(), TlsPolicy::Verify);
        assert_eq!((smtp.port(), smtp.security.min_cert_days()), (587, None));
        assert_eq!(smtp.timeout, Interval::from_secs(10));
        assert_eq!(parsed.kind(), "smtp");
        for (tls, port) in [("tls", 465), ("none", 25)] {
            let Check::Smtp(smtp) = check(&format!(r#"smtp = {{ host = "h", tls = "{tls}" }}"#))
            else {
                panic!("not smtp");
            };
            assert_eq!(smtp.port(), port, "{tls}");
        }
        let full = check(
            r#"smtp = { host = "h", port = 25, tls = "tls", certificate = "insecure", min_cert_days = 14, timeout = "3s" }"#,
        );
        assert_eq!(check(&toml::to_string(&full).unwrap()), full);
        let Check::Smtp(smtp) = &full else { panic!("not smtp") };
        assert_eq!(smtp.port(), 25);
        assert_eq!(smtp.security.min_cert_days(), Some(14));
        assert!(toml::from_str::<Check>(r#"smtp = { host = "h", tls = "ssl" }"#).is_err());
        assert!(toml::from_str::<Check>(r#"smtp = { host = "h", tsl = "tls" }"#).is_err());
    }

    #[test]
    fn smtp_certificate_expiry_needs_tls() {
        let Check::Smtp(smtp) = check(r#"smtp = { host = "h", min_cert_days = 7 }"#) else {
            panic!("not smtp");
        };
        assert_eq!(smtp.security.min_cert_days(), Some(7));
        let err =
            toml::from_str::<Check>(r#"smtp = { host = "h", tls = "none", min_cert_days = 7 }"#)
                .unwrap_err()
                .to_string();
        assert!(err.contains("a certificate expiry check (min_cert_days) needs TLS"), "{err}");
        let err = SmtpSecurity::new(SmtpTls::None, TlsPolicy::Verify, Some(7)).unwrap_err();
        assert_eq!(err.to_string(), "a certificate expiry check (min_cert_days) needs TLS");
        assert_eq!(check(r#"smtp = { host = "h", tls = "none" }"#).kind(), "smtp");
    }
}
