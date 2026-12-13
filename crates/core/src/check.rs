//! What a monitor checks: [`Check`], one variant per kind, and each kind's
//! configuration.
//!
//! The small kinds live here; a kind with rules, secrets or a parser of its
//! own has a submodule, and URL and header redaction has one too.

use std::{collections::BTreeMap, fmt, net::SocketAddr, num::NonZero, str::FromStr};

use serde::{Deserialize, Serialize};

use crate::{Interval, ParseError, RuleError};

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
/// or WebSocket URL names its kind's scheme, and all but a database URL a
/// host, HTTP and WebSocket headers are valid and a WebSocket check leaves
/// the handshake's own alone, a push token is long enough, an MQTT topic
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
///
/// The authority may be empty here: a database URL such as
/// `postgres:///app?host=/run/postgresql` names a Unix socket that way. A
/// kind that always connects to a host checks that too, with [`url_host`].
fn url_scheme(url: &str, schemes: &[&str]) -> Result<(), RuleError> {
    let scheme = url.split_once("://").map(|(scheme, _)| scheme);
    if scheme.is_some_and(|scheme| schemes.contains(&scheme)) {
        return Ok(());
    }
    let expected = schemes.iter().map(|s| format!("`{s}://`")).collect::<Vec<_>>().join(" or ");
    let shown = redact_url(url);
    Err(RuleError::new(format!("URL `{shown}` must start with {expected}")))
}

/// Whether `url`, which [`url_scheme`] has accepted, names a host after
/// its `://` (and any userinfo), so `http://`, `ws://:80/` and
/// `redis://user@/0` are refused. The error shows the URL as
/// [`redact_url`] does.
fn url_host(url: &str) -> Result<(), RuleError> {
    let rest = url.split_once("://").map_or("", |(_, rest)| rest);
    let authority = rest.split(['/', '\\', '?', '#']).next().unwrap_or_default();
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    let host = if host_port.starts_with('[') {
        host_port.split_once(']').map_or(host_port, |(host, _)| host).trim_start_matches('[')
    } else {
        host_port.split(':').next().unwrap_or_default()
    };
    if host.trim().is_empty() {
        let shown = redact_url(url);
        return Err(RuleError::new(format!("URL `{shown}` has no host")));
    }
    Ok(())
}

/// Whether `headers` can all be sent: each name an RFC 9110 token (ASCII
/// letters, digits and the punctuation the RFC allows, no space), each value
/// free of control characters but tab (CR, LF and NUL among them), as an
/// HTTP client requires. The error names the header and never shows its
/// value, which may be a credential.
fn header_rules(headers: &BTreeMap<String, String>) -> Result<(), RuleError> {
    for (name, value) in headers {
        let token = |b: u8| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b);
        if name.is_empty() || !name.bytes().all(token) {
            return Err(RuleError::new(format!(
                "header name {name:?} is not valid: use letters, digits and !#$%&'*+-.^_`|~"
            )));
        }
        if value.chars().any(|c| c != '\t' && c.is_ascii_control()) {
            return Err(RuleError::new(format!(
                "header `{name}` has a control character (such as CR, LF or NUL) in its value"
            )));
        }
    }
    Ok(())
}

/// A host name or IP address to connect to: any text that is not blank.
///
/// Whether the name resolves is learnt only when the check runs; a blank
/// one never could, so it is refused when parsed or deserialized.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Host(String);

impl Host {
    /// The host as written.
    #[must_use = "reading the host has no effect on its own"]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for Host {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        non_blank("host", s).map(Self)
    }
}

impl fmt::Display for Host {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The name a DNS check looks up: any text that is not blank.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct DnsName(String);

impl DnsName {
    /// The name as written.
    #[must_use = "reading the name has no effect on its own"]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for DnsName {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        non_blank("DNS name", s).map(Self)
    }
}

impl fmt::Display for DnsName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// `s`, owned, unless it is empty or only white space.
fn non_blank(what: &'static str, s: &str) -> Result<String, ParseError> {
    if s.trim().is_empty() {
        return Err(ParseError::new(what, s, "it must not be blank"));
    }
    Ok(s.to_owned())
}

crate::parse::serde_via_string!(Host, DnsName);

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
    pub host: Host,
    /// The port.
    pub port: u16,
}

/// A DNS lookup of `name`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DnsCheck {
    /// The name to look up.
    pub name: DnsName,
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
    pub host: Host,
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
            assert_refused(toml, json, error);
        }
    }

    /// Asserts that `toml` and `json`, the same check, are refused with
    /// `error`, and that neither error shows `s3cret`.
    fn assert_refused(toml: &str, json: &str, error: &str) {
        let err = refused_check(toml);
        assert!(err.contains(error) && !err.contains("s3cret"), "{toml}: {err}");
        let err = serde_json::from_str::<Check>(json).unwrap_err().to_string();
        assert!(err.contains(error) && !err.contains("s3cret"), "{json}: {err}");
    }

    #[test]
    fn bad_header_names_and_values_cannot_be_deserialized() {
        for (toml, json, error) in [
            (
                r#"http = { url = "http://h", headers = { "bad header" = "s3cret" } }"#,
                r#"{"http": {"url": "http://h", "headers": {"bad header": "s3cret"}}}"#,
                r#"header name "bad header" is not valid"#,
            ),
            (
                r#"http = { url = "http://h", headers = { Authorization = "s3cret\r\nX: y" } }"#,
                r#"{"http": {"url": "http://h", "headers": {"Authorization": "s3cret\r\nX: y"}}}"#,
                "header `Authorization` has a control character (such as CR, LF or NUL) in its value",
            ),
            (
                r#"websocket = { url = "ws://h", headers = { "X:Y" = "s3cret" } }"#,
                r#"{"websocket": {"url": "ws://h", "headers": {"X:Y": "s3cret"}}}"#,
                r#"header name "X:Y" is not valid"#,
            ),
            (
                r#"websocket = { url = "ws://h", headers = { X-Token = "s3cret\u0000" } }"#,
                r#"{"websocket": {"url": "ws://h", "headers": {"X-Token": "s3cret\u0000"}}}"#,
                "header `X-Token` has a control character (such as CR, LF or NUL) in its value",
            ),
        ] {
            assert_refused(toml, json, error);
        }
    }

    #[test]
    fn urls_without_a_host_cannot_be_deserialized() {
        for (toml, json, error) in [
            (
                r#"http = { url = "http://" }"#,
                r#"{"http": {"url": "http://"}}"#,
                "URL `http://` has no host",
            ),
            (
                r#"websocket = { url = "wss://u:s3cret@:443/ws" }"#,
                r#"{"websocket": {"url": "wss://u:s3cret@:443/ws"}}"#,
                "URL `wss://u:***@:443/ws` has no host",
            ),
            (
                r#"mqtt = { url = "mqtt://[]:1883" }"#,
                r#"{"mqtt": {"url": "mqtt://[]:1883"}}"#,
                "has no host",
            ),
            (
                r#"redis = { url = "redis:///0" }"#,
                r#"{"redis": {"url": "redis:///0"}}"#,
                "has no host",
            ),
        ] {
            assert_refused(toml, json, error);
        }
    }

    #[test]
    fn blank_hosts_and_dns_names_cannot_be_deserialized() {
        for (toml, json, error) in [
            (
                r#"tcp = { host = "", port = 1 }"#,
                r#"{"tcp": {"host": "", "port": 1}}"#,
                "invalid host ``: it must not be blank",
            ),
            (
                r#"ping = { host = "  " }"#,
                r#"{"ping": {"host": "  "}}"#,
                "invalid host `  `: it must not be blank",
            ),
            (
                r#"dns = { name = "" }"#,
                r#"{"dns": {"name": ""}}"#,
                "invalid DNS name ``: it must not be blank",
            ),
            (
                r#"smtp = { host = " " }"#,
                r#"{"smtp": {"host": " "}}"#,
                "invalid host ` `: it must not be blank",
            ),
            (
                r#"snmp = { host = "", oid = "1.3.6.1.2.1.1.3.0" }"#,
                r#"{"snmp": {"host": "", "oid": "1.3.6.1.2.1.1.3.0"}}"#,
                "invalid host ``: it must not be blank",
            ),
        ] {
            assert_refused(toml, json, error);
        }
    }

    #[test]
    fn a_refused_header_leaves_an_http_checks_headers_as_they_were() {
        let mut http = HttpCheck::new("https://h/".to_owned()).unwrap();
        let good = BTreeMap::from([("Accept".to_owned(), "text/html".to_owned())]);
        http.set_headers(good.clone()).unwrap();
        let bad = BTreeMap::from([("X".to_owned(), "a\0b".to_owned())]);
        assert!(http.set_headers(bad).is_err());
        assert_eq!(http.headers(), &good);
        // Tab, non-ASCII text and every token character are allowed.
        let fine = BTreeMap::from([("!#$%&'*+-.^_`|~09azAZ".to_owned(), "a\tb é".to_owned())]);
        assert!(http.set_headers(fine).is_ok());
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
            r#"postgres = { url = "postgres:///app?host=/run/postgresql" }"#,
            r#"tcp = { host = "db.internal", port = 5432 }"#,
            r#"dns = { name = "example.com", record = "MX" }"#,
            r#"http = { url = "https://u:pw@[::1]:8443/x", headers = { X-Probe = "1" } }"#,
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
