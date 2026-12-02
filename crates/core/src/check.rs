//! What a monitor checks: [`Check`], one variant per kind, and each kind's
//! configuration.
//!
//! The small kinds live here; a kind with rules, secrets or a parser of its
//! own has a submodule, and URL and header redaction has one too.

use std::{net::SocketAddr, num::NonZero};

use serde::{Deserialize, Serialize};

use crate::{Interval, RuleError};

mod database;
mod docker;
mod http;
mod mqtt;
mod push;
mod redact;
mod smtp;
mod snmp;
mod websocket;

pub use database::{DatabaseCheck, RedisCheck};
pub use docker::{ContainerName, DockerCheck, DockerHost, TcpAddress, UnixSocket};
pub use http::{FollowRedirects, HttpCheck, Method};
pub use mqtt::{MqttCheck, MqttSubscription};
pub use push::PushCheck;
pub use redact::{SECRET_QUERY_KEYS, redact_url};
pub use smtp::{SmtpCheck, SmtpSecurity, SmtpTls};
pub use snmp::{Oid, SnmpCheck, SnmpExpect};
pub use websocket::WebSocketCheck;

/// What a monitor checks, one variant per kind.
///
/// In TOML the kind is the single key of the table:
/// `check = { http = { url = "https://example.com" } }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Check {
    /// An HTTP(S) request.
    Http(HttpCheck),
    /// A TCP connection.
    Tcp(TcpCheck),
    /// A DNS lookup.
    Dns(DnsCheck),
    /// ICMP echo requests.
    Ping(PingCheck),
    /// A passive check: the monitored service calls valycheck's push URL.
    Push(PushCheck),
    /// A PostgreSQL connection and query.
    Postgres(DatabaseCheck),
    /// A MySQL connection and query.
    Mysql(DatabaseCheck),
    /// A Redis connection and `PING`.
    Redis(RedisCheck),
    /// A Docker container's state, read from the Docker Engine API.
    Docker(DockerCheck),
    /// An SMTP server's greeting and `EHLO`, over TLS when asked.
    Smtp(SmtpCheck),
    /// An SNMP v2c GET of one OID, with an optional value expectation.
    Snmp(SnmpCheck),
    /// An MQTT broker connection, and optionally a message on a topic.
    Mqtt(MqttCheck),
    /// A WebSocket upgrade, then optionally a message sent and a reply
    /// expected.
    #[serde(rename = "websocket")]
    WebSocket(WebSocketCheck),
}

impl Check {
    /// The kind's name as written in the config: `"http"`, `"tcp"`, `"dns"`,
    /// `"ping"`, `"push"`, `"postgres"`, `"mysql"`, `"redis"`, `"docker"`, `"smtp"`,
    /// `"snmp"`, `"mqtt"` or `"websocket"`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Http(_) => "http",
            Self::Tcp(_) => "tcp",
            Self::Dns(_) => "dns",
            Self::Ping(_) => "ping",
            Self::Push(_) => "push",
            Self::Postgres(_) => "postgres",
            Self::Mysql(_) => "mysql",
            Self::Redis(_) => "redis",
            Self::Docker(_) => "docker",
            Self::Smtp(_) => "smtp",
            Self::Snmp(_) => "snmp",
            Self::Mqtt(_) => "mqtt",
            Self::WebSocket(_) => "websocket",
        }
    }

    /// The rules a check's fields must meet beyond their types: a database,
    /// MQTT or WebSocket check's URL names its kind's scheme, a WebSocket
    /// check's headers leave the handshake's own alone, and a push check's
    /// token is at least [`PushCheck::MIN_TOKEN_LEN`] characters.
    ///
    /// The other kinds' rules are carried by their types (an MQTT topic
    /// filter, an SMTP certificate expiry check that needs TLS), so a value
    /// that breaks them cannot be built.
    ///
    /// # Errors
    ///
    /// The first rule the check breaks.
    pub fn check_rules(&self) -> Result<(), RuleError> {
        match self {
            Self::Postgres(db) => url_scheme(&db.url, &["postgres", "postgresql"]),
            Self::Mysql(db) => url_scheme(&db.url, &["mysql"]),
            Self::Redis(redis) => url_scheme(&redis.url, &["redis", "rediss"]),
            Self::Mqtt(mqtt) => url_scheme(&mqtt.url, &["mqtt", "mqtts"]),
            Self::WebSocket(ws) => ws.check_rules(),
            Self::Push(push) => push.check_rules(),
            // No rules beyond their types. An HTTP URL's scheme is left to the
            // client, which names an unsupported one when the check runs.
            Self::Http(_)
            | Self::Tcp(_)
            | Self::Dns(_)
            | Self::Ping(_)
            | Self::Docker(_)
            | Self::Smtp(_)
            | Self::Snmp(_) => Ok(()),
        }
    }
}

/// The timeout of a check that does not set one, whatever its kind: 10
/// seconds. Each kind's `DEFAULT_TIMEOUT` is this.
const DEFAULT_TIMEOUT: Interval = Interval::from_secs(10);

/// The serde default of every kind's `timeout`.
const fn default_timeout() -> Interval {
    DEFAULT_TIMEOUT
}

/// Whether `url` starts with one of `schemes` and `://`. The error shows
/// the URL as [`redact_url`] does.
fn url_scheme(url: &str, schemes: &[&str]) -> Result<(), RuleError> {
    let scheme = url.split_once("://").map(|(scheme, _)| scheme);
    if scheme.is_some_and(|scheme| schemes.contains(&scheme)) {
        return Ok(());
    }
    let expected = schemes.iter().map(|s| format!("`{s}://`")).collect::<Vec<_>>().join(" or ");
    let shown = redact_url(url);
    Err(RuleError::new(format!("URL `{shown}` must start with {expected}")))
}

/// How a TLS check treats the server's certificate.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TlsPolicy {
    /// Verify the certificate chain and host name.
    #[default]
    Verify,
    /// Accept any certificate (self-signed, expired, wrong host).
    Insecure,
}

/// A TCP connection to `host:port`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TcpCheck {
    /// The host name or IP address.
    pub host: String,
    /// The port.
    pub port: u16,
}

/// A DNS lookup of `name`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DnsCheck {
    /// The name to look up.
    pub name: String,
    /// The record type; `A` when left out.
    #[serde(default)]
    pub record: RecordType,
    /// The resolver to ask, as `ip:port`; the system resolver when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolver: Option<SocketAddr>,
    /// Records the answer must contain; any answer will do when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub expected: Vec<String>,
}

/// A DNS record type, written in capitals (`"AAAA"`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum RecordType {
    /// IPv4 address.
    #[default]
    A,
    /// IPv6 address.
    Aaaa,
    /// Canonical name.
    Cname,
    /// Mail exchanger.
    Mx,
    /// Name server.
    Ns,
    /// Text.
    Txt,
    /// Service locator.
    Srv,
    /// Certification authority authorization.
    Caa,
    /// Pointer (reverse lookup).
    Ptr,
    /// Start of authority.
    Soa,
}

/// ICMP echo requests to `host`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PingCheck {
    /// The host name or IP address.
    pub host: String,
    /// How many echo requests to send; one when left out, never zero.
    #[serde(default = "default_ping_count")]
    pub count: NonZero<u8>,
}

const fn default_ping_count() -> NonZero<u8> {
    NonZero::<u8>::MIN
}

/// `toml`, a check table such as `tcp = { host = "h", port = 1 }`, parsed.
#[cfg(test)]
fn parse_check(toml: &str) -> Check {
    toml::from_str(toml).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_less_kinds_pass_check_rules() {
        for ok in [
            r#"tcp = { host = "h", port = 1 }"#,
            r#"http = { url = "ftp://h" }"#,
            r#"ping = { host = "h" }"#,
            r#"smtp = { host = "h", tls = "none" }"#,
        ] {
            assert_eq!(parse_check(ok).check_rules(), Ok(()), "{ok}");
        }
    }

    #[test]
    fn ping_count_defaults_to_one_and_is_never_zero() {
        let Check::Ping(ping) = parse_check(r#"ping = { host = "h" }"#) else { panic!("not ping") };
        assert_eq!(ping.count.get(), 1);
        assert!(toml::from_str::<Check>(r#"ping = { host = "h", count = 0 }"#).is_err());
    }
}
