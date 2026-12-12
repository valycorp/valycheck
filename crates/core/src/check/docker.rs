use std::{
    fmt,
    path::{Path, PathBuf},
    str::FromStr,
};

use serde::{Deserialize, Serialize};

use crate::ParseError;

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
/// then letters, digits, `_`, `.` or `-`, at most
/// [`ContainerName::MAX_LEN`] in all.
///
/// The name goes into the Docker API's request path as it is, so the
/// characters that could leave that path segment (`/`, `?`, `%`, `..` at
/// the start) are refused here.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ContainerName(String);

impl ContainerName {
    /// The longest container name or id accepted, in characters: Docker's
    /// own limit on a name, so no container can have a longer one.
    pub const MAX_LEN: usize = 255;

    /// The name as written.
    #[must_use = "reading the container name has no effect on its own"]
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
        if s.len() > Self::MAX_LEN {
            return Err(err(&format!("it must be at most {} characters", Self::MAX_LEN)));
        }
        Ok(Self(s.to_owned()))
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
/// supported. The variants' payloads are built only by parsing (or
/// [`DockerHost::unix`]), so every `DockerHost` writes back as text that
/// parses to it again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum DockerHost {
    /// A Unix socket at an absolute path.
    Unix(UnixSocket),
    /// A TCP address, `host:port` (an IPv6 host in brackets).
    Tcp(TcpAddress),
}

/// The absolute, UTF-8 path of a Docker daemon's Unix socket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnixSocket(PathBuf);

impl UnixSocket {
    /// The socket's path.
    #[must_use = "reading the socket path has no effect on its own"]
    pub fn path(&self) -> &Path {
        &self.0
    }
}

/// A Docker daemon's TCP address, `host:port`: a DNS name, an IPv4 address
/// or a bracketed IPv6 address, and a port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TcpAddress(String);

impl TcpAddress {
    /// The address as written, `host:port`.
    #[must_use = "reading the address has no effect on its own"]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl DockerHost {
    /// The Docker daemon's default socket.
    pub const DEFAULT_SOCKET: &str = "/var/run/docker.sock";

    /// The Unix socket at `path`.
    ///
    /// # Errors
    ///
    /// `path` is not absolute, or not UTF-8.
    pub fn unix(path: &Path) -> Result<Self, ParseError> {
        match path.to_str() {
            Some(path) => format!("unix://{path}").parse(),
            None => Err(ParseError::new(
                "Docker host",
                &path.display().to_string(),
                "a unix socket path must be UTF-8",
            )),
        }
    }
}

impl Default for DockerHost {
    fn default() -> Self {
        Self::Unix(UnixSocket(PathBuf::from(Self::DEFAULT_SOCKET)))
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
            return Ok(Self::Unix(UnixSocket(PathBuf::from(path))));
        }
        if let Some(address) = s.strip_prefix("tcp://") {
            let valid = address
                .rsplit_once(':')
                .is_some_and(|(host, port)| valid_tcp_host(host) && valid_tcp_port(port));
            if !valid {
                return Err(err(
                    "a tcp address needs a host and a port, as in tcp://127.0.0.1:2375",
                ));
            }
            return Ok(Self::Tcp(TcpAddress(address.to_owned())));
        }
        Err(err("expected unix:///path/to/docker.sock or tcp://host:port"))
    }
}

/// A DNS name, an IPv4 address or a bracketed IPv6 address. A name is
/// labels joined by `.` (one trailing `.` allowed), each of letters,
/// digits, `-` and `_` with a letter or digit in it, so neither `...`
/// nor `-` nor `a..b` is a name.
fn valid_tcp_host(host: &str) -> bool {
    if let Some(inner) = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        return inner.parse::<std::net::Ipv6Addr>().is_ok();
    }
    let name = host.strip_suffix('.').unwrap_or(host);
    !name.is_empty()
        && name.split('.').all(|label| {
            label.bytes().any(|b| b.is_ascii_alphanumeric())
                && label.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        })
}

/// A TCP port written as ASCII digits only (no sign), from 1 to 65535.
fn valid_tcp_port(port: &str) -> bool {
    !port.is_empty()
        && port.bytes().all(|b| b.is_ascii_digit())
        && port.parse::<u16>().is_ok_and(|port| port != 0)
}

impl fmt::Display for DockerHost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unix(socket) => write!(f, "unix://{}", socket.0.display()),
            Self::Tcp(address) => write!(f, "tcp://{}", address.0),
        }
    }
}

crate::parse::serde_via_string!(ContainerName, DockerHost);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn container_names_follow_docker() {
        for ok in ["web", "a", "0f3c9", "my_app.1-blue"] {
            assert_eq!(ok.parse::<ContainerName>().unwrap().as_str(), ok);
        }
        for bad in ["", "/web", "-web", ".web", "../x", "a/b", "a?b", "a%2F", "a b", "é"] {
            assert!(bad.parse::<ContainerName>().is_err(), "{bad:?}");
        }
        let longest = "a".repeat(ContainerName::MAX_LEN);
        assert_eq!(longest.parse::<ContainerName>().unwrap().as_str(), longest);
        let err = format!("{longest}a").parse::<ContainerName>().unwrap_err().to_string();
        let limit = format!("it must be at most {} characters", ContainerName::MAX_LEN);
        assert!(err.ends_with(&limit), "{err}");
    }

    #[test]
    fn docker_hosts_parse_and_display_as_written() {
        for text in [
            "unix:///var/run/docker.sock",
            "tcp://127.0.0.1:2375",
            "tcp://[::1]:2375",
            "tcp://docker.internal:2375",
            "tcp://docker-1.internal.:65535",
            "tcp://my_host:1",
        ] {
            assert_eq!(text.parse::<DockerHost>().unwrap().to_string(), text);
        }
        assert_eq!(
            DockerHost::default(),
            DockerHost::unix(Path::new(DockerHost::DEFAULT_SOCKET)).unwrap()
        );
        for bad in [
            "/var/run/docker.sock",
            "unix://docker.sock",
            "tcp://host",
            "tcp://:2375",
            "tcp://h:99999",
            "tcp://h:+2375",
            "tcp://h:0",
            "tcp://h:",
            "tcp://...:2375",
            "tcp://-:2375",
            "tcp://a..b:2375",
            "tcp://.h:2375",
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
    fn every_docker_host_round_trips() {
        let socket = DockerHost::unix(Path::new("/run/user/1000/docker.sock")).unwrap();
        let DockerHost::Unix(unix) = &socket else { panic!("not unix: {socket:?}") };
        assert_eq!(unix.path(), Path::new("/run/user/1000/docker.sock"));
        let tcp: DockerHost = "tcp://[::1]:2375".parse().unwrap();
        let DockerHost::Tcp(address) = &tcp else { panic!("not tcp: {tcp:?}") };
        assert_eq!(address.as_str(), "[::1]:2375");
        for host in [DockerHost::default(), socket, tcp] {
            let text = host.to_string();
            assert_eq!(text.parse::<DockerHost>(), Ok(host));
        }
        assert!(DockerHost::unix(Path::new("relative.sock")).is_err());
    }
}
