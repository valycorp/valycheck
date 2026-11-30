use std::{
    borrow::Cow, collections::BTreeMap, fmt, hint::black_box, net::SocketAddr, num::NonZeroU8,
    path::PathBuf, str::FromStr, time::Duration,
};

use serde::{Deserialize, Serialize};

use crate::{Assertion, Cmp, Interval, ParseError};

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

    /// The rules a check's fields must meet beyond their types: a database
    /// or WebSocket check's URL names its kind's scheme (and a WebSocket
    /// check's headers leave the handshake's own alone), an MQTT check's topic
    /// is a valid topic filter, and an SMTP check that asks for a
    /// certificate's expiry uses TLS.
    ///
    /// # Errors
    ///
    /// The first rule the check breaks, as a lower-case phrase.
    pub fn check_rules(&self) -> Result<(), String> {
        match self {
            Self::Postgres(db) => url_scheme(&db.url, &["postgres", "postgresql"]),
            Self::Mysql(db) => url_scheme(&db.url, &["mysql"]),
            Self::Redis(redis) => url_scheme(&redis.url, &["redis", "rediss"]),
            Self::Smtp(smtp) => smtp.check_rules(),
            Self::Mqtt(mqtt) => {
                url_scheme(&mqtt.url, &["mqtt", "mqtts"])?;
                mqtt.topic_rules()
            }
            Self::WebSocket(ws) => ws.check_rules(),
            _ => Ok(()),
        }
    }
}

/// Whether `url` starts with one of `schemes` and `://`.
fn url_scheme(url: &str, schemes: &[&str]) -> Result<(), String> {
    let scheme = url.split_once("://").map(|(scheme, _)| scheme);
    if scheme.is_some_and(|scheme| schemes.contains(&scheme)) {
        return Ok(());
    }
    let expected = schemes.iter().map(|s| format!("`{s}://`")).collect::<Vec<_>>().join(" or ");
    let shown = redact_url(url);
    Err(format!("URL `{shown}` must start with {expected}"))
}

/// An HTTP(S) request whose response must meet every assertion.
///
/// The URL may carry a password, so [`fmt::Debug`] shows it as [`redact_url`]
/// does. Header values often carry one too (`Authorization`), so
/// [`fmt::Debug`] shows only their names.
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
    #[serde(default = "default_http_timeout")]
    pub timeout: Interval,
    /// Whether to verify the server's certificate; verified when left out.
    #[serde(default)]
    pub tls: TlsPolicy,
    /// The conditions the response must meet, all of them, written `assert`.
    #[serde(rename = "assert", default, skip_serializing_if = "Vec::is_empty")]
    pub assertions: Vec<Assertion>,
}

impl HttpCheck {
    /// The timeout of a check that does not set one: 10 seconds.
    pub const DEFAULT_TIMEOUT: Interval = Interval::from_secs(10);
}

impl fmt::Debug for HttpCheck {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { url, method, headers, timeout, tls, assertions } = self;
        f.debug_struct("HttpCheck")
            .field("url", &redact_url(url))
            .field("method", method)
            .field("headers", &headers.keys().map(|name| (name, "***")).collect::<BTreeMap<_, _>>())
            .field("timeout", timeout)
            .field("tls", tls)
            .field("assertions", assertions)
            .finish()
    }
}

const fn default_http_timeout() -> Interval {
    HttpCheck::DEFAULT_TIMEOUT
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

/// How an HTTPS check treats the server's certificate.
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
    pub count: NonZeroU8,
}

const fn default_ping_count() -> NonZeroU8 {
    NonZeroU8::MIN
}

/// A passive check: the service calls the push URL carrying `token`, and the
/// monitor is down when no call arrives within the interval plus `grace`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PushCheck {
    /// The secret that identifies this monitor in its push URL.
    pub token: String,
    /// Extra time allowed after the interval; none when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grace: Option<Interval>,
}

impl PushCheck {
    /// Whether `token` is this monitor's token.
    ///
    /// The comparison takes the same time wherever the first differing byte
    /// is, so a caller probing the push URL learns nothing from response
    /// times about how much of a token it guessed. Only a length mismatch
    /// returns early, and the length is no secret.
    #[must_use]
    pub fn accepts(&self, token: &str) -> bool {
        let (expected, given) = (self.token.as_bytes(), token.as_bytes());
        if expected.len() != given.len() {
            return false;
        }
        let diff = expected.iter().zip(given).fold(0, |acc, (a, b)| acc | (a ^ b));
        black_box(diff) == 0
    }

    /// How long the monitor waits for a push before counting a failure: the
    /// monitor's `interval` plus the grace period.
    #[must_use]
    pub fn window(&self, interval: Interval) -> Interval {
        let grace = self.grace.map_or(Duration::ZERO, Interval::as_duration);
        Interval::new(interval.as_duration().saturating_add(grace)).unwrap_or(interval)
    }
}

/// A connection to a PostgreSQL or MySQL server that runs `query`.
///
/// `url` is the driver's connection URL (`postgres://user:password@host/db`,
/// `mysql://...`), so it may hold a password: [`fmt::Debug`] shows it as
/// [`redact_url`] does.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DatabaseCheck {
    /// The connection URL, TLS options (`sslmode`, `ssl-mode`) included.
    pub url: String,
    /// The statement to run once connected; `SELECT 1` when left out.
    #[serde(default = "default_query")]
    pub query: String,
    /// How long connecting and the query may take together; 10 seconds when
    /// left out.
    #[serde(default = "default_database_timeout")]
    pub timeout: Interval,
}

impl DatabaseCheck {
    /// The query of a check that does not set one.
    pub const DEFAULT_QUERY: &str = "SELECT 1";
    /// The timeout of a check that does not set one: 10 seconds.
    pub const DEFAULT_TIMEOUT: Interval = Interval::from_secs(10);
}

fn default_query() -> String {
    DatabaseCheck::DEFAULT_QUERY.to_owned()
}

const fn default_database_timeout() -> Interval {
    DatabaseCheck::DEFAULT_TIMEOUT
}

impl fmt::Debug for DatabaseCheck {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { url, query, timeout } = self;
        f.debug_struct("DatabaseCheck")
            .field("url", &redact_url(url))
            .field("query", query)
            .field("timeout", timeout)
            .finish()
    }
}

/// A connection to a Redis server that answers `PING`, after `AUTH` and
/// `SELECT` when the URL asks for them.
///
/// `url` is `redis://[[username]:password@]host[:port][/db]`, or `rediss://`
/// for TLS, so it may hold a password: [`fmt::Debug`] shows it as
/// [`redact_url`] does.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RedisCheck {
    /// The connection URL.
    pub url: String,
    /// How long connecting and the commands may take together; 10 seconds
    /// when left out.
    #[serde(default = "default_database_timeout")]
    pub timeout: Interval,
    /// Whether to verify a `rediss://` server's certificate; verified when
    /// left out.
    #[serde(default)]
    pub tls: TlsPolicy,
}

impl fmt::Debug for RedisCheck {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { url, timeout, tls } = self;
        f.debug_struct("RedisCheck")
            .field("url", &redact_url(url))
            .field("timeout", timeout)
            .field("tls", tls)
            .finish()
    }
}

/// A connection to an MQTT broker that accepts it and, when `topic` is set,
/// delivers a message on that topic (a retained one counts) within the
/// timeout, whose payload holds `contains` when that is set too.
///
/// `url` is `mqtt://[username[:password]@]host[:port]`, or `mqtts://` for
/// TLS, so it may hold a password: [`fmt::Debug`] shows it as [`redact_url`]
/// does.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MqttCheck {
    /// The broker's URL.
    pub url: String,
    /// The topic filter to subscribe to (`+` and `#` wildcards allowed);
    /// when left out the check only connects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
    /// Text the message's payload must contain; any message on the topic will
    /// do when left out. Needs `topic`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contains: Option<String>,
    /// How long connecting and waiting for the message may take together; 10
    /// seconds when left out.
    #[serde(default = "default_mqtt_timeout")]
    pub timeout: Interval,
    /// Whether to verify an `mqtts://` broker's certificate; verified when
    /// left out.
    #[serde(default)]
    pub tls: TlsPolicy,
}

impl MqttCheck {
    /// The timeout of a check that does not set one: 10 seconds.
    pub const DEFAULT_TIMEOUT: Interval = Interval::from_secs(10);

    /// The topic is a valid MQTT topic filter, and `contains` comes with one.
    fn topic_rules(&self) -> Result<(), String> {
        let Some(topic) = &self.topic else {
            return match self.contains {
                Some(_) => Err("`contains` needs a `topic` to read messages from".to_owned()),
                None => Ok(()),
            };
        };
        let err = |reason: &str| Err(format!("topic `{topic}` {reason}"));
        if topic.is_empty() {
            return Err("the topic must not be empty".to_owned());
        }
        if topic.len() > usize::from(u16::MAX) {
            return err("is longer than 65535 bytes");
        }
        if topic.contains('\0') {
            return err("must not contain a NUL character");
        }
        let mut levels = topic.split('/').peekable();
        while let Some(level) = levels.next() {
            if level.contains('#') && (level != "#" || levels.peek().is_some()) {
                return err("may hold `#` only as its whole last level");
            }
            if level.contains('+') && level != "+" {
                return err("may hold `+` only as a whole level");
            }
        }
        Ok(())
    }
}

const fn default_mqtt_timeout() -> Interval {
    MqttCheck::DEFAULT_TIMEOUT
}

impl fmt::Debug for MqttCheck {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { url, topic, contains, timeout, tls } = self;
        f.debug_struct("MqttCheck")
            .field("url", &redact_url(url))
            .field("topic", topic)
            .field("contains", contains)
            .field("timeout", timeout)
            .field("tls", tls)
            .finish()
    }
}

/// A WebSocket connection to `url`: the upgrade handshake must succeed and,
/// when set, `send` is sent and the first data message that comes back
/// must contain `expect`.
///
/// `url` may carry a token (in its userinfo or a `password` query
/// parameter): [`fmt::Debug`] shows it as [`redact_url`] does. Header
/// values often carry one too, so [`fmt::Debug`] shows only their names.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WebSocketCheck {
    /// The URL to connect to, `ws://` or `wss://`.
    pub url: String,
    /// Extra headers sent with the upgrade request, as the HTTP check sends
    /// its own; the handshake's own headers
    /// ([`WebSocketCheck::HANDSHAKE_HEADERS`]) may not be set.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    /// A text message to send once connected; nothing when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub send: Option<String>,
    /// Text the first data message from the server must contain; no message
    /// is awaited when left out, and `""` accepts any message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<String>,
    /// How long connecting, the handshake and the exchange may take
    /// together; 10 seconds when left out.
    #[serde(default = "default_websocket_timeout")]
    pub timeout: Interval,
    /// Whether to verify a `wss://` server's certificate; verified when left
    /// out.
    #[serde(default)]
    pub tls: TlsPolicy,
}

impl WebSocketCheck {
    /// The timeout of a check that does not set one: 10 seconds.
    pub const DEFAULT_TIMEOUT: Interval = Interval::from_secs(10);

    /// The headers the upgrade handshake sets itself, which `headers` may
    /// not replace (compared without case). `Host` and
    /// `Sec-WebSocket-Protocol` may be set.
    pub const HANDSHAKE_HEADERS: [&str; 4] =
        ["Connection", "Upgrade", "Sec-WebSocket-Key", "Sec-WebSocket-Version"];

    /// The rules beyond the types: the URL is `ws://` or `wss://` and no
    /// header replaces one of [`Self::HANDSHAKE_HEADERS`].
    fn check_rules(&self) -> Result<(), String> {
        url_scheme(&self.url, &["ws", "wss"])?;
        let reserved = self.headers.keys().find(|name| {
            Self::HANDSHAKE_HEADERS.iter().any(|own| own.eq_ignore_ascii_case(name.trim()))
        });
        match reserved {
            Some(name) => Err(format!("header `{name}` is set by the WebSocket handshake")),
            None => Ok(()),
        }
    }
}

const fn default_websocket_timeout() -> Interval {
    WebSocketCheck::DEFAULT_TIMEOUT
}

impl fmt::Debug for WebSocketCheck {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { url, headers, send, expect, timeout, tls } = self;
        f.debug_struct("WebSocketCheck")
            .field("url", &redact_url(url))
            .field("headers", &headers.keys().map(|name| (name, "***")).collect::<BTreeMap<_, _>>())
            .field("send", send)
            .field("expect", expect)
            .field("timeout", timeout)
            .field("tls", tls)
            .finish()
    }
}

/// `url` with the password in its userinfo, if any, replaced by `***`:
/// `postgres://app:s3cret@db/app` becomes `postgres://app:***@db/app`.
///
/// A `password` query parameter, which PostgreSQL URLs accept, is replaced too:
/// `postgres://db/app?password=s3cret` becomes `postgres://db/app?password=***`.
///
/// Text without `://` after a valid scheme is not read as a URL, so all of it
/// is shown as `***`: it may still hold a password, as `postgres:/app:s3cret@db`
/// and `postgres:/app:s3cret@db?next=https://example.com` do. An `@`
/// after the authority makes it ambiguous where the userinfo ends, as in
/// `mysql://app:sec/ret@db`, so all of it after the scheme is shown as `***`.
#[must_use]
pub fn redact_url(url: &str) -> Cow<'_, str> {
    let Some((scheme, rest)) = url.split_once("://") else { return Cow::Borrowed("***") };
    if !is_scheme(scheme) {
        return Cow::Borrowed("***");
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let tail = rest.get(authority.len()..).unwrap_or_default();
    if tail.contains('@') {
        return Cow::Owned(format!("{scheme}://***"));
    }
    let userinfo = authority
        .rsplit_once('@')
        .and_then(|(userinfo, host)| Some((userinfo.split_once(':')?.0, host)));
    let query = redact_query_password(tail);
    match (userinfo, query) {
        (None, Cow::Borrowed(_)) => Cow::Borrowed(url),
        (None, Cow::Owned(tail)) => Cow::Owned(format!("{scheme}://{authority}{tail}")),
        (Some((user, host)), tail) => Cow::Owned(format!("{scheme}://{user}:***@{host}{tail}")),
    }
}

/// Whether `text` is a URL scheme: a letter, then letters, digits, `+`, `-`
/// or `.`.
fn is_scheme(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// The path, query and fragment of a URL with the value of every `password`
/// query parameter replaced by `***`.
fn redact_query_password(tail: &str) -> Cow<'_, str> {
    let Some((path, after)) = tail.split_once('?') else { return Cow::Borrowed(tail) };
    let (query, fragment) = after.find('#').map_or((after, ""), |at| after.split_at(at));
    let is_password = |pair: &str| {
        pair.split_once('=').is_some_and(|(key, _)| {
            // URL parsers drop ASCII tabs and newlines before they read the key.
            let key: String = key.chars().filter(|c| !matches!(c, '\t' | '\n' | '\r')).collect();
            percent_decoded(&key) == b"password"
        })
    };
    if !query.split('&').any(is_password) {
        return Cow::Borrowed(tail);
    }
    let query: Vec<&str> = query
        .split('&')
        .map(|pair| if is_password(pair) { "password=***" } else { pair })
        .collect();
    Cow::Owned(format!("{path}?{}{fragment}", query.join("&")))
}

/// `text` with its `%XX` escapes decoded and `+` read as a space, as URL
/// query parsers read a parameter name: `%70assword` is `password`.
fn percent_decoded(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        let escaped = tail
            .get(..2)
            .filter(|hex| byte == b'%' && hex.iter().all(u8::is_ascii_hexdigit))
            .and_then(|hex| u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok());
        if let Some(decoded) = escaped {
            out.push(decoded);
            rest = tail.get(2..).unwrap_or_default();
        } else {
            out.push(if byte == b'+' { b' ' } else { byte });
            rest = tail;
        }
    }
    out
}

/// An SMTP server that greets with `220` and accepts `EHLO`, then `QUIT`.
///
/// With `tls = "starttls"` (the default) the server must offer `STARTTLS`,
/// and the check upgrades the connection and says `EHLO` again; with
/// `tls = "tls"` the connection is TLS from the start (SMTPS). Over TLS the
/// certificate is verified unless `certificate = "insecure"`, its expiry is
/// recorded, and `min_cert_days` fails the check when fewer days are left.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SmtpCheck {
    /// The server's host name or IP address, also the name its certificate
    /// is checked against.
    pub host: String,
    /// The port; by default 587 with STARTTLS, 465 with TLS and 25 without.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// How the connection is secured; STARTTLS when left out.
    #[serde(default)]
    pub tls: SmtpTls,
    /// Whether to verify the server's certificate; verified when left out.
    #[serde(default)]
    pub certificate: TlsPolicy,
    /// The fewest days the certificate must still be valid for; not checked
    /// when left out. Needs TLS.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_cert_days: Option<u16>,
    /// How long the whole conversation may take; 10 seconds when left out.
    #[serde(default = "default_smtp_timeout")]
    pub timeout: Interval,
}

impl SmtpCheck {
    /// The timeout of a check that does not set one: 10 seconds.
    pub const DEFAULT_TIMEOUT: Interval = Interval::from_secs(10);

    /// The port to connect to: `port`, or the default of `tls`.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port.unwrap_or_else(|| self.tls.default_port())
    }

    fn check_rules(&self) -> Result<(), String> {
        if self.min_cert_days.is_some() && self.tls == SmtpTls::None {
            return Err("a certificate expiry check (min_cert_days) needs TLS".to_owned());
        }
        Ok(())
    }
}

const fn default_smtp_timeout() -> Interval {
    SmtpCheck::DEFAULT_TIMEOUT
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
    #[must_use]
    pub const fn default_port(self) -> u16 {
        match self {
            Self::Starttls => 587,
            Self::Tls => 465,
            Self::None => 25,
        }
    }
}

/// A Docker container that must be running, and healthy when it has a
/// health check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DockerCheck {
    /// The container's name or id.
    pub container: ContainerName,
    /// Where the Docker Engine API listens; `unix:///var/run/docker.sock`
    /// when left out.
    #[serde(default)]
    pub host: DockerHost,
}

/// A container name or id as Docker accepts it: an ASCII letter or digit,
/// then letters, digits, `_`, `.` or `-`, at most 255 in all.
///
/// The name goes into the Docker API's request path as it is, so the
/// characters that could leave that path segment (`/`, `?`, `%`, `..` at
/// the start) are refused here.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ContainerName(String);

impl ContainerName {
    /// The name as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for ContainerName {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let err = |reason: &str| ParseError::new("container name", s, reason);
        let mut chars = s.chars();
        match chars.next() {
            None => return Err(err("it must not be empty")),
            Some(first) if !first.is_ascii_alphanumeric() => {
                return Err(err("it must start with a letter or digit"));
            }
            Some(_) => {}
        }
        if !chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')) {
            return Err(err("only letters, digits, `_`, `.` and `-` are allowed"));
        }
        if s.len() > 255 {
            return Err(err("it must be at most 255 characters"));
        }
        Ok(Self(s.to_owned()))
    }
}

impl TryFrom<String> for ContainerName {
    type Error = ParseError;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        s.parse()
    }
}

impl From<ContainerName> for String {
    fn from(name: ContainerName) -> Self {
        name.0
    }
}

impl fmt::Display for ContainerName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Where the Docker Engine API listens, written as Docker's own
/// `DOCKER_HOST`: `unix:///path/to/docker.sock` or `tcp://host:port`.
///
/// TCP is plain HTTP: a daemon behind TLS (`tcp://...:2376`) is not
/// supported.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum DockerHost {
    /// A Unix socket at an absolute path.
    Unix(PathBuf),
    /// A TCP address, `host:port` (an IPv6 host in brackets).
    Tcp(String),
}

impl DockerHost {
    /// The Docker daemon's default socket.
    pub const DEFAULT_SOCKET: &str = "/var/run/docker.sock";
}

impl Default for DockerHost {
    fn default() -> Self {
        Self::Unix(PathBuf::from(Self::DEFAULT_SOCKET))
    }
}

impl FromStr for DockerHost {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let err = |reason: &str| ParseError::new("Docker host", s, reason);
        if let Some(path) = s.strip_prefix("unix://") {
            if !path.starts_with('/') {
                return Err(err(
                    "a unix socket path must be absolute, as in unix:///var/run/docker.sock",
                ));
            }
            return Ok(Self::Unix(PathBuf::from(path)));
        }
        if let Some(address) = s.strip_prefix("tcp://") {
            let valid = address
                .rsplit_once(':')
                .is_some_and(|(host, port)| valid_tcp_host(host) && port.parse::<u16>().is_ok());
            if !valid {
                return Err(err(
                    "a tcp address needs a host and a port, as in tcp://127.0.0.1:2375",
                ));
            }
            return Ok(Self::Tcp(address.to_owned()));
        }
        Err(err("expected unix:///path/to/docker.sock or tcp://host:port"))
    }
}

/// A DNS name, an IPv4 address or a bracketed IPv6 address.
fn valid_tcp_host(host: &str) -> bool {
    if let Some(inner) = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        return inner.parse::<std::net::Ipv6Addr>().is_ok();
    }
    !host.is_empty()
        && host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_'))
}

impl TryFrom<String> for DockerHost {
    type Error = ParseError;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        s.parse()
    }
}

impl From<DockerHost> for String {
    fn from(host: DockerHost) -> Self {
        host.to_string()
    }
}

impl fmt::Display for DockerHost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unix(path) => write!(f, "unix://{}", path.display()),
            Self::Tcp(address) => write!(f, "tcp://{address}"),
        }
    }
}

/// An SNMP v2c `GET` of `oid` from the agent at `host:port`: up when the
/// agent answers with a value for it that meets `expect`, if set.
///
/// The community string is SNMP v2c's password, so [`fmt::Debug`] shows it
/// as `***`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnmpCheck {
    /// The agent's host name or IP address.
    pub host: String,
    /// The agent's UDP port; 161 when left out.
    #[serde(default = "default_snmp_port")]
    pub port: u16,
    /// The community string; `public` when left out.
    #[serde(default = "default_community")]
    pub community: String,
    /// The object to read, such as `1.3.6.1.2.1.1.3.0` (sysUpTime).
    pub oid: Oid,
    /// The condition the value must meet; any value will do when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<SnmpExpect>,
}

impl SnmpCheck {
    /// The port of a check that does not set one.
    pub const DEFAULT_PORT: u16 = 161;
    /// The community of a check that does not set one.
    pub const DEFAULT_COMMUNITY: &str = "public";
}

const fn default_snmp_port() -> u16 {
    SnmpCheck::DEFAULT_PORT
}

fn default_community() -> String {
    SnmpCheck::DEFAULT_COMMUNITY.to_owned()
}

impl fmt::Debug for SnmpCheck {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { host, port, community: _, oid, expect } = self;
        f.debug_struct("SnmpCheck")
            .field("host", host)
            .field("port", port)
            .field("community", &"***")
            .field("oid", oid)
            .field("expect", expect)
            .finish()
    }
}

/// The condition an SNMP value must meet: it compares to `value` with `op`,
/// as a JSON pointer assertion's value does.
///
/// Integers, counters, gauges and time ticks read as numbers, an octet
/// string as text (as `0x` and hex digits when it is not UTF-8), an object
/// identifier or IP address in its dotted form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnmpExpect {
    /// How to compare; equality when left out.
    #[serde(default)]
    pub op: Cmp,
    /// The value to compare with.
    pub value: serde_json::Value,
}

/// An SNMP object identifier, written dotted: `1.3.6.1.2.1.1.3.0` (a
/// leading `.` is accepted and dropped).
///
/// It has two to 128 arcs, the first 0, 1 or 2 and, under 0 or 1, the
/// second below 40, as BER can encode it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Oid(Vec<u32>);

impl Oid {
    /// The most arcs an OID may have in SNMP (RFC 3416).
    pub const MAX_ARCS: usize = 128;

    /// The arcs, in order.
    #[must_use]
    pub fn arcs(&self) -> &[u32] {
        &self.0
    }
}

impl FromStr for Oid {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let err = |reason: &str| ParseError::new("OID", s, reason);
        let dotted = s.strip_prefix('.').unwrap_or(s);
        let arcs = dotted
            .split('.')
            .map(|arc| {
                if arc.is_empty() || !arc.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(err("expected numbers separated by dots, as in 1.3.6.1.2.1.1.3.0"));
                }
                arc.parse::<u32>().map_err(|_| err("an arc is above 4294967295"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        match arcs.as_slice() {
            [] | [_] => Err(err("it needs at least two arcs")),
            _ if arcs.len() > Self::MAX_ARCS => Err(err("it has more than 128 arcs")),
            [first, ..] if *first > 2 => Err(err("the first arc must be 0, 1 or 2")),
            [first, second, ..] if *first < 2 && *second >= 40 => {
                Err(err("under 0 or 1, the second arc must be below 40"))
            }
            _ => Ok(Self(arcs)),
        }
    }
}

impl TryFrom<String> for Oid {
    type Error = ParseError;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        s.parse()
    }
}

impl From<Oid> for String {
    fn from(oid: Oid) -> Self {
        oid.to_string()
    }
}

impl fmt::Display for Oid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut arcs = self.0.iter();
        if let Some(first) = arcs.next() {
            write!(f, "{first}")?;
        }
        arcs.try_for_each(|arc| write!(f, ".{arc}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push(token: &str, grace: Option<u64>) -> PushCheck {
        PushCheck { token: token.to_owned(), grace: grace.map(Interval::from_secs) }
    }

    #[test]
    fn accepts_only_the_exact_token() {
        let check = push("s3cret-token", None);
        assert!(check.accepts("s3cret-token"));
        assert!(!check.accepts("s3cret-tokem"));
        assert!(!check.accepts("x3cret-token"));
        assert!(!check.accepts("s3cret"));
        assert!(!check.accepts("s3cret-token-and-more"));
        assert!(!check.accepts(""));
    }

    #[test]
    fn window_is_the_interval_plus_the_grace() {
        let interval = Interval::from_secs(30);
        assert_eq!(push("t", None).window(interval), interval);
        assert_eq!(push("t", Some(10)).window(interval), Interval::from_secs(40));
    }

    fn check(toml: &str) -> Check {
        toml::from_str(toml).unwrap()
    }

    #[test]
    fn database_checks_deserialize_with_their_defaults() {
        let Check::Postgres(pg) = check(r#"postgres = { url = "postgres://db/app" }"#) else {
            panic!("not postgres");
        };
        assert_eq!(pg.query, "SELECT 1");
        assert_eq!(pg.timeout, Interval::from_secs(10));
        let mysql = check(r#"mysql = { url = "mysql://db/app", query = "DO 1", timeout = "2s" }"#);
        let Check::Mysql(mysql) = mysql else { panic!("not mysql") };
        assert_eq!((mysql.query.as_str(), mysql.timeout), ("DO 1", Interval::from_secs(2)));
        let Check::Redis(redis) = check(r#"redis = { url = "redis://cache" }"#) else {
            panic!("not redis");
        };
        assert_eq!((redis.timeout, redis.tls), (Interval::from_secs(10), TlsPolicy::Verify));
        assert!(toml::from_str::<Check>(r#"redis = { url = "redis://c", query = "x" }"#).is_err());
    }

    #[test]
    fn database_checks_round_trip_and_name_their_kind() {
        for (text, kind) in [
            (r#"postgres = { url = "postgres://db/app", query = "SELECT 2" }"#, "postgres"),
            (r#"mysql = { url = "mysql://db/app" }"#, "mysql"),
            (r#"redis = { url = "redis://cache/1" }"#, "redis"),
            (r#"redis = { url = "rediss://cache/1", tls = "insecure" }"#, "redis"),
        ] {
            let parsed = check(text);
            assert_eq!(parsed.kind(), kind);
            assert_eq!(check(&toml::to_string(&parsed).unwrap()), parsed);
        }
    }

    #[test]
    fn database_urls_must_name_their_kinds_scheme() {
        for ok in [
            r#"postgres = { url = "postgres://db/app" }"#,
            r#"postgres = { url = "postgresql://db/app" }"#,
            r#"mysql = { url = "mysql://db/app" }"#,
            r#"redis = { url = "redis://cache" }"#,
            r#"redis = { url = "rediss://cache" }"#,
            r#"tcp = { host = "h", port = 1 }"#,
        ] {
            assert_eq!(check(ok).check_rules(), Ok(()), "{ok}");
        }
        let err = check(r#"postgres = { url = "mysql://u:pw@db/app" }"#).check_rules().unwrap_err();
        assert_eq!(
            err,
            "URL `mysql://u:***@db/app` must start with `postgres://` or `postgresql://`"
        );
        let err = check(r#"redis = { url = "http://cache" }"#).check_rules().unwrap_err();
        assert!(err.ends_with("must start with `redis://` or `rediss://`"), "{err}");
        assert!(check(r#"mysql = { url = "db" }"#).check_rules().is_err());
    }

    #[test]
    fn urls_are_redacted_in_debug_output() {
        assert_eq!(
            redact_url("postgres://app:s3cret@db:5432/app?x=1"),
            "postgres://app:***@db:5432/app?x=1"
        );
        assert_eq!(redact_url("redis://:p@ss@cache/0"), "redis://:***@cache/0");
        assert_eq!(redact_url("redis://cache/0"), "redis://cache/0");
        assert_eq!(redact_url("mysql://root@db"), "mysql://root@db");
        assert_eq!(redact_url("not a url"), "***");
        assert_eq!(redact_url("postgres:/app:s3cret@db/app"), "***");
        assert_eq!(redact_url("mysql://app:sec/ret@db/app"), "mysql://***");
        assert_eq!(redact_url("postgres:/app:s3cret@db/app?next=https://example.com"), "***");
        assert_eq!(redact_url("postgres://app:s3?cret@db/app"), "postgres://***");
        assert_eq!(redact_url("postgres://app:p@x/y@db/app"), "postgres://***");
        assert_eq!(
            redact_url("postgres://db/app?sslmode=require&password=s3cret#f"),
            "postgres://db/app?sslmode=require&password=***#f"
        );
        assert_eq!(
            redact_url("postgres://app:pw@db/app?password=s3cret"),
            "postgres://app:***@db/app?password=***"
        );
        assert_eq!(redact_url("postgres://db/app?passwords=x"), "postgres://db/app?passwords=x");
        assert_eq!(
            redact_url("postgres://db/app?x=%41&%70assword=s3cret"),
            "postgres://db/app?x=%41&password=***"
        );
        assert_eq!(
            redact_url("postgres://db/app?pass%2Bword=x"),
            "postgres://db/app?pass%2Bword=x"
        );
        assert_eq!(redact_url("postgres://db/app?pass\tword=x"), "postgres://db/app?password=***");
    }

    #[test]
    fn password_query_parameters_are_redacted_in_diagnostics() {
        let query = check(r#"postgres = { url = "postgres://db/app?password=s3cret" }"#);
        let Check::Postgres(db) = &query else { panic!("not postgres") };
        assert_eq!(db.url, "postgres://db/app?password=s3cret");
        let shown = format!("{query:?}");
        assert!(!shown.contains("s3cret") && shown.contains("password=***"), "{shown}");
        let err = check(r#"mysql = { url = "postgres://db/app?password=s3cret" }"#)
            .check_rules()
            .unwrap_err();
        assert!(!err.contains("s3cret") && err.contains("password=***"), "{err}");

        let encoded = check(r#"postgres = { url = "postgres://db/app?%70assword=s3cret" }"#);
        let shown = format!("{encoded:?}");
        assert!(!shown.contains("s3cret") && shown.contains("password=***"), "{shown}");
        let err = check(r#"mysql = { url = "postgres://db/app?%70assword=s3cret" }"#)
            .check_rules()
            .unwrap_err();
        assert!(!err.contains("s3cret") && err.contains("password=***"), "{err}");
    }

    #[test]
    fn userinfo_passwords_are_redacted_in_debug_output() {
        let pg = check(r#"postgres = { url = "postgres://app:s3cret@db/app" }"#);
        let redis = check(r#"redis = { url = "redis://:s3cret@cache" }"#);
        for shown in [format!("{pg:?}"), format!("{redis:?}")] {
            assert!(!shown.contains("s3cret"), "{shown}");
            assert!(shown.contains(":***@"), "{shown}");
        }
    }

    #[test]
    fn smtp_checks_deserialize_with_their_defaults_and_round_trip() {
        let parsed = check(r#"smtp = { host = "mail.example.com" }"#);
        let Check::Smtp(smtp) = &parsed else { panic!("not smtp") };
        assert_eq!(smtp.tls, SmtpTls::Starttls);
        assert_eq!(smtp.certificate, TlsPolicy::Verify);
        assert_eq!((smtp.port(), smtp.min_cert_days), (587, None));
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
        assert!(toml::from_str::<Check>(r#"smtp = { host = "h", tls = "ssl" }"#).is_err());
    }

    #[test]
    fn smtp_certificate_expiry_needs_tls() {
        assert_eq!(check(r#"smtp = { host = "h", min_cert_days = 7 }"#).check_rules(), Ok(()));
        let err = check(r#"smtp = { host = "h", tls = "none", min_cert_days = 7 }"#)
            .check_rules()
            .unwrap_err();
        assert_eq!(err, "a certificate expiry check (min_cert_days) needs TLS");
        assert_eq!(check(r#"smtp = { host = "h", tls = "none" }"#).check_rules(), Ok(()));
    }

    #[test]
    fn mqtt_checks_round_trip_with_their_defaults() {
        let Check::Mqtt(plain) = check(r#"mqtt = { url = "mqtt://broker" }"#) else {
            panic!("not mqtt");
        };
        assert_eq!((plain.topic, plain.contains), (None, None));
        assert_eq!((plain.timeout, plain.tls), (MqttCheck::DEFAULT_TIMEOUT, TlsPolicy::Verify));
        let full = check(
            r#"mqtt = { url = "mqtts://u:pw@broker:8884", topic = "a/+/status", contains = "online", timeout = "3s", tls = "insecure" }"#,
        );
        let Check::Mqtt(secure) = &full else { panic!("not mqtt") };
        assert_eq!(secure.tls, TlsPolicy::Insecure);
        assert_eq!(full.kind(), "mqtt");
        assert_eq!(check(&toml::to_string(&full).unwrap()), full);
        assert!(toml::from_str::<Check>(r#"mqtt = { url = "mqtt://b", query = "x" }"#).is_err());
    }

    #[test]
    fn mqtt_checks_follow_the_topic_rules() {
        for ok in [
            r#"mqtt = { url = "mqtt://broker" }"#,
            r#"mqtt = { url = "mqtt://broker", topic = "a/b" }"#,
            r#"mqtt = { url = "mqtt://broker", topic = "a/+/c", contains = "on" }"#,
            r##"mqtt = { url = "mqtt://broker", topic = "#" }"##,
            r#"mqtt = { url = "mqtt://broker", topic = "a/#" }"#,
            r#"mqtt = { url = "mqtt://broker", topic = "/" }"#,
            r#"mqtt = { url = "mqtts://broker", topic = "a/b", tls = "insecure" }"#,
        ] {
            assert_eq!(check(ok).check_rules(), Ok(()), "{ok}");
        }
        for (bad, error) in [
            (
                r#"mqtt = { url = "ws://u:pw@broker" }"#,
                "URL `ws://u:***@broker` must start with `mqtt://` or `mqtts://`",
            ),
            (
                r#"mqtt = { url = "mqtt://b", contains = "on" }"#,
                "`contains` needs a `topic` to read messages from",
            ),
            (r#"mqtt = { url = "mqtt://b", topic = "" }"#, "the topic must not be empty"),
            (
                r#"mqtt = { url = "mqtt://b", topic = "a/#/c" }"#,
                "topic `a/#/c` may hold `#` only as its whole last level",
            ),
            (
                r#"mqtt = { url = "mqtt://b", topic = "a#" }"#,
                "topic `a#` may hold `#` only as its whole last level",
            ),
            (
                r#"mqtt = { url = "mqtt://b", topic = "a/b+" }"#,
                "topic `a/b+` may hold `+` only as a whole level",
            ),
            (
                r#"mqtt = { url = "mqtt://b", topic = "a\u0000" }"#,
                "topic `a\0` must not contain a NUL character",
            ),
        ] {
            assert_eq!(check(bad).check_rules().unwrap_err(), error, "{bad}");
        }
    }

    #[test]
    fn mqtt_passwords_are_redacted_in_debug_output() {
        let shown = format!("{:?}", check(r#"mqtt = { url = "mqtt://app:s3cret@broker" }"#));
        assert!(!shown.contains("s3cret") && shown.contains("app:***@"), "{shown}");
    }

    #[test]
    fn websocket_checks_deserialize_round_trip_and_redact() {
        let Check::WebSocket(ws) = check(r#"websocket = { url = "wss://u:s3cret@h/ws" }"#) else {
            panic!("not websocket");
        };
        assert_eq!((ws.send.as_deref(), ws.expect.as_deref()), (None, None));
        assert_eq!((ws.timeout, ws.tls), (Interval::from_secs(10), TlsPolicy::Verify));
        let shown = format!("{ws:?}");
        assert!(!shown.contains("s3cret") && shown.contains("u:***@h"), "{shown}");

        let full = check(
            r#"websocket = { url = "ws://h/ws", send = "ping", expect = "pong", timeout = "2s", tls = "insecure" }"#,
        );
        assert_eq!(full.kind(), "websocket");
        assert_eq!(check(&toml::to_string(&full).unwrap()), full);
        assert!(toml::from_str::<Check>(r#"websocket = { url = "ws://h", query = "x" }"#).is_err());

        assert_eq!(full.check_rules(), Ok(()));
        let err = check(r#"websocket = { url = "https://h/ws" }"#).check_rules().unwrap_err();
        assert!(err.ends_with("must start with `ws://` or `wss://`"), "{err}");
    }

    #[test]
    fn websocket_headers_round_trip_hide_their_values_and_leave_the_handshake_alone() {
        let with_headers = check(
            r#"websocket = { url = "wss://h/ws", headers = { Authorization = "Bearer s3cret", Host = "h.internal" } }"#,
        );
        let Check::WebSocket(ws) = &with_headers else { panic!("not websocket") };
        assert_eq!(ws.headers.get("Authorization").map(String::as_str), Some("Bearer s3cret"));
        assert_eq!(check(&toml::to_string(&with_headers).unwrap()), with_headers);
        assert_eq!(with_headers.check_rules(), Ok(()));
        let shown = format!("{ws:?}");
        assert!(!shown.contains("s3cret") && !shown.contains("h.internal"), "{shown}");
        assert!(shown.contains(r#""Authorization": "***""#), "{shown}");

        let err =
            check(r#"websocket = { url = "ws://h/ws", headers = { "sec-websocket-key" = "x" } }"#)
                .check_rules()
                .unwrap_err();
        assert_eq!(err, "header `sec-websocket-key` is set by the WebSocket handshake");
    }

    #[test]
    fn http_debug_hides_header_values_and_the_url_password() {
        let with_headers = check(
            r#"http = { url = "https://u:pw@h/health", headers = { Authorization = "Bearer s3cret" } }"#,
        );
        let Check::Http(http) = &with_headers else { panic!("not http") };
        let shown = format!("{http:?}");
        assert!(!shown.contains("s3cret") && !shown.contains(":pw@"), "{shown}");
        assert!(shown.contains(r#""Authorization": "***""#), "{shown}");
        assert!(shown.contains("https://u:***@h/health"), "{shown}");
    }

    #[test]
    fn container_names_follow_docker() {
        for ok in ["web", "a", "0f3c9", "my_app.1-blue"] {
            assert_eq!(ok.parse::<ContainerName>().unwrap().as_str(), ok);
        }
        for bad in ["", "/web", "-web", ".web", "../x", "a/b", "a?b", "a%2F", "a b", "é"] {
            assert!(bad.parse::<ContainerName>().is_err(), "{bad:?}");
        }
        assert!("a".repeat(256).parse::<ContainerName>().is_err());
    }

    #[test]
    fn docker_hosts_parse_and_display_as_written() {
        for text in [
            "unix:///var/run/docker.sock",
            "tcp://127.0.0.1:2375",
            "tcp://[::1]:2375",
            "tcp://docker.internal:2375",
        ] {
            assert_eq!(text.parse::<DockerHost>().unwrap().to_string(), text);
        }
        assert_eq!(
            DockerHost::default(),
            DockerHost::Unix(PathBuf::from(DockerHost::DEFAULT_SOCKET))
        );
        for bad in [
            "/var/run/docker.sock",
            "unix://docker.sock",
            "tcp://host",
            "tcp://:2375",
            "tcp://h:99999",
            "tcp://bad/path:2375",
            "tcp://::1:2375",
            "tcp://[nope]:2375",
            "tcp://user@h:2375",
            "http://h:2375",
            "npipe:////./pipe/docker_engine",
        ] {
            assert!(bad.parse::<DockerHost>().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn snmp_checks_deserialize_with_their_defaults_and_round_trip() {
        let Check::Snmp(snmp) = check(r#"snmp = { host = "switch", oid = ".1.3.6.1.2.1.1.3.0" }"#)
        else {
            panic!("not snmp");
        };
        assert_eq!((snmp.port, snmp.community.as_str()), (161, "public"));
        assert_eq!(snmp.oid.arcs(), [1, 3, 6, 1, 2, 1, 1, 3, 0]);
        assert_eq!(snmp.expect, None);
        let text = r#"snmp = { host = "h", port = 1161, community = "c", oid = "1.3.6.1.2.1.2.2.1.8.1", expect = { op = "ge", value = 1 } }"#;
        let parsed = check(text);
        assert_eq!(parsed.kind(), "snmp");
        assert_eq!(check(&toml::to_string(&parsed).unwrap()), parsed);
        let Check::Snmp(snmp) = parsed else { panic!("not snmp") };
        assert_eq!(snmp.expect, Some(SnmpExpect { op: Cmp::Ge, value: 1.into() }));
        assert!(
            toml::from_str::<Check>(r#"snmp = { host = "h", oid = "1.3", version = 1 }"#).is_err()
        );
    }

    #[test]
    fn snmp_communities_are_redacted_in_debug_output() {
        let snmp = check(r#"snmp = { host = "h", community = "s3cret", oid = "1.3.6" }"#);
        let shown = format!("{snmp:?}");
        assert!(!shown.contains("s3cret") && shown.contains("***"), "{shown}");
    }

    #[test]
    fn oids_have_at_most_128_arcs() {
        let oid = |arcs: usize| format!("1.3{}", ".0".repeat(arcs - 2));
        assert_eq!(oid(128).parse::<Oid>().unwrap().arcs().len(), 128);
        let err = oid(129).parse::<Oid>().unwrap_err().to_string();
        assert!(err.ends_with("it has more than 128 arcs"), "{err}");
    }

    #[test]
    fn oids_parse_and_display_dotted() {
        for (text, shown) in [
            ("1.3.6.1.2.1.1.3.0", "1.3.6.1.2.1.1.3.0"),
            (".1.3.6.1", "1.3.6.1"),
            ("0.39", "0.39"),
            ("2.999.4294967295", "2.999.4294967295"),
        ] {
            assert_eq!(text.parse::<Oid>().unwrap().to_string(), shown);
        }
        for bad in [
            "",
            ".",
            "1",
            "1.",
            "1..3",
            "3.1",
            "1.40",
            "a.b",
            "1.3.-6",
            "1.3.+6",
            "1.4294967296",
            " 1.3",
        ] {
            let err = bad.parse::<Oid>().expect_err(bad).to_string();
            assert!(err.starts_with(&format!("invalid OID `{bad}`")), "{err}");
        }
    }
}
