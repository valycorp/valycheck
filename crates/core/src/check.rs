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

pub use database::{
    DatabaseCheck, DatabaseKind, Mysql, MysqlCheck, Postgres, PostgresCheck, RedisCheck,
};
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
///
/// Each kind's rules beyond its field types (an HTTP, database, Redis, MQTT
/// or WebSocket URL names its kind's scheme, a WebSocket check leaves the
/// handshake's own headers alone, a push token is long enough, an MQTT topic
/// filter is valid, an SMTP certificate expiry check has TLS) are enforced
/// by the kind's constructor, which deserializing goes through too, so a
/// value that breaks them cannot be built.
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
    Postgres(PostgresCheck),
    /// A MySQL connection and query.
    Mysql(MysqlCheck),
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
    #[must_use = "reading the kind has no effect on its own"]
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
}

/// The timeout of a check that does not set one, whatever its kind: 10
/// seconds. Each kind's `DEFAULT_TIMEOUT` is this, and so is the deadline of
/// a kind that has no `timeout` of its own.
pub const DEFAULT_TIMEOUT: Interval = Interval::from_secs(10);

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

/// The error `toml`, a check table that breaks a rule, is refused with.
#[cfg(test)]
fn refused_check(toml: &str) -> String {
    match toml::from_str::<Check>(toml) {
        Ok(check) => panic!("{toml} parsed as {check:?}"),
        // The message alone: the error's display also quotes the TOML it was
        // given, secrets included, as it does for any parse error.
        Err(err) => err.message().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_breaking_checks_cannot_be_deserialized_from_toml_or_json() {
        for (toml, json, error) in [
            (
                r#"http = { url = "ftp://u:pw@h/x" }"#,
                r#"{"http": {"url": "ftp://u:pw@h/x"}}"#,
                "URL `ftp://u:***@h/x` must start with `http://` or `https://`",
            ),
            (
                r#"postgres = { url = "mysql://u:pw@db/app" }"#,
                r#"{"postgres": {"url": "mysql://u:pw@db/app"}}"#,
                "URL `mysql://u:***@db/app` must start with `postgres://` or `postgresql://`",
            ),
            (
                r#"mysql = { url = "postgres://db/app" }"#,
                r#"{"mysql": {"url": "postgres://db/app"}}"#,
                "must start with `mysql://`",
            ),
            (
                r#"redis = { url = "http://cache" }"#,
                r#"{"redis": {"url": "http://cache"}}"#,
                "must start with `redis://` or `rediss://`",
            ),
            (
                r#"mqtt = { url = "ws://broker" }"#,
                r#"{"mqtt": {"url": "ws://broker"}}"#,
                "must start with `mqtt://` or `mqtts://`",
            ),
            (
                r#"websocket = { url = "https://h/ws" }"#,
                r#"{"websocket": {"url": "https://h/ws"}}"#,
                "must start with `ws://` or `wss://`",
            ),
            (
                r#"websocket = { url = "ws://h/ws", headers = { Connection = "close" } }"#,
                r#"{"websocket": {"url": "ws://h/ws", "headers": {"Connection": "close"}}}"#,
                "header `Connection` is set by the WebSocket handshake",
            ),
            (
                r#"push = { token = "short" }"#,
                r#"{"push": {"token": "short"}}"#,
                "push token must be at least 16 characters",
            ),
        ] {
            let err = refused_check(toml);
            assert!(err.contains(error), "{toml}: {err}");
            let err = serde_json::from_str::<Check>(json).unwrap_err().to_string();
            assert!(err.contains(error), "{json}: {err}");
        }
    }

    #[test]
    fn rule_abiding_checks_round_trip_through_json() {
        for toml in [
            r#"postgres = { url = "postgresql://db/app", query = "SELECT 2" }"#,
            r#"mysql = { url = "mysql://db/app" }"#,
            r#"redis = { url = "rediss://cache", tls = "insecure" }"#,
            r#"mqtt = { url = "mqtts://broker", topic = "a/b" }"#,
            r#"websocket = { url = "wss://h/ws", headers = { Host = "h" } }"#,
            r#"push = { token = "s3cret-0123456789", grace = "5m" }"#,
            r#"http = { url = "http://h", method = "HEAD", assert = [{ status = "2xx" }] }"#,
        ] {
            let check = parse_check(toml);
            let json = serde_json::to_string(&check).unwrap();
            assert_eq!(serde_json::from_str::<Check>(&json).unwrap(), check, "{toml}");
        }
    }

    #[test]
    fn ping_count_defaults_to_one_and_is_never_zero() {
        let Check::Ping(ping) = parse_check(r#"ping = { host = "h" }"#) else { panic!("not ping") };
        assert_eq!(ping.count.get(), 1);
        assert!(toml::from_str::<Check>(r#"ping = { host = "h", count = 0 }"#).is_err());
    }
}
