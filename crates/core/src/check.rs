use std::{
    collections::BTreeMap, fmt, hint::black_box, net::SocketAddr, num::NonZeroU8, path::PathBuf,
    str::FromStr, time::Duration,
};

use serde::{Deserialize, Serialize};

use crate::{Assertion, Interval, ParseError};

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
    /// A Docker container's state, read from the Docker Engine API.
    Docker(DockerCheck),
}

impl Check {
    /// The kind's name as written in the config: `"http"`, `"tcp"`, `"dns"`,
    /// `"ping"`, `"push"` or `"docker"`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Http(_) => "http",
            Self::Tcp(_) => "tcp",
            Self::Dns(_) => "dns",
            Self::Ping(_) => "ping",
            Self::Push(_) => "push",
            Self::Docker(_) => "docker",
        }
    }
}

/// An HTTP(S) request whose response must meet every assertion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
}
