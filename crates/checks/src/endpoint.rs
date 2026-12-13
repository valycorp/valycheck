//! Where a URL-configured check connects (Redis, MQTT, WebSocket), over TLS
//! when the scheme is the secure one.

use std::{
    fmt, io,
    pin::Pin,
    str::Utf8Error,
    task::{Context, Poll},
};

use percent_encoding::percent_decode_str;
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::TcpStream,
};
use tokio_rustls::client::TlsStream;
use url::Url;
use valycheck_core::TlsPolicy;

use crate::{
    Certificate, quote,
    tls::{self, Alpn},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Schemes {
    pub(crate) plain: &'static str,
    pub(crate) secure: &'static str,
    pub(crate) port: u16,
    pub(crate) secure_port: u16,
}

/// Where a check's URL points. No `Debug`: `url::Url`'s prints the password.
pub(crate) struct Endpoint {
    /// The URL as parsed, so a Unicode host name is in its Punycode form.
    pub(crate) url: Url,
    /// The host, without the brackets of an IPv6 address.
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) tls: bool,
}

/// Why a URL names no endpoint; its `Display` follows "invalid ... URL: ".
#[derive(Debug)]
pub(crate) enum UrlError {
    Parse(url::ParseError),
    Scheme {
        schemes: Schemes,
        got: String,
    },
    NoHost,
    /// A percent-encoded user name or password is not UTF-8.
    Encoding(Utf8Error),
}

impl fmt::Display for UrlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse(err) => write!(f, "{err}"),
            Self::Scheme { schemes, got } => {
                write!(f, "the scheme must be {} or {}, not {got}", schemes.plain, schemes.secure)
            }
            Self::NoHost => f.write_str("no host"),
            Self::Encoding(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for UrlError {}

/// Why the connection could not be made; its `Display` is the down reason.
#[derive(Debug)]
pub(crate) enum ConnectError {
    Tcp { addr: String, source: io::Error },
    Tls(tls::Error),
}

impl fmt::Display for ConnectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Tcp { addr, source } => write!(f, "connecting to {addr} failed: {source}"),
            Self::Tls(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for ConnectError {}

/// The TLS stream is boxed: it is far larger than a TCP one, and every
/// check's future would carry the difference.
pub(crate) enum Stream {
    Plain(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
}

impl AsyncRead for Stream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match &mut *self {
            Self::Plain(tcp) => Pin::new(tcp).poll_read(cx, buf),
            Self::Tls(tls) => Pin::new(&mut **tls).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for Stream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match &mut *self {
            Self::Plain(tcp) => Pin::new(tcp).poll_write(cx, buf),
            Self::Tls(tls) => Pin::new(&mut **tls).poll_write(cx, buf),
        }
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match &mut *self {
            Self::Plain(tcp) => Pin::new(tcp).poll_flush(cx),
            Self::Tls(tls) => Pin::new(&mut **tls).poll_flush(cx),
        }
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match &mut *self {
            Self::Plain(tcp) => Pin::new(tcp).poll_shutdown(cx),
            Self::Tls(tls) => Pin::new(&mut **tls).poll_shutdown(cx),
        }
    }
}

impl Endpoint {
    pub(crate) fn parse(url: &str, schemes: Schemes) -> Result<Self, UrlError> {
        let url = Url::parse(url).map_err(UrlError::Parse)?;
        let (tls, default_port) = match url.scheme() {
            scheme if scheme == schemes.plain => (false, schemes.port),
            scheme if scheme == schemes.secure => (true, schemes.secure_port),
            other => return Err(UrlError::Scheme { schemes, got: other.to_owned() }),
        };
        let host = url.host_str().filter(|h| !h.is_empty()).ok_or(UrlError::NoHost)?;
        let host = host.trim_start_matches('[').trim_end_matches(']').to_owned();
        let port = url.port().unwrap_or(default_port);
        Ok(Self { url, host, port, tls })
    }

    pub(crate) fn username(&self) -> Result<String, UrlError> {
        decode(self.url.username())
    }

    pub(crate) fn password(&self) -> Result<Option<String>, UrlError> {
        self.url.password().map(decode).transpose()
    }

    pub(crate) async fn connect(
        &self,
        policy: TlsPolicy,
        alpn: Alpn,
        certificate: &mut Certificate,
    ) -> Result<Stream, ConnectError> {
        let tcp = TcpStream::connect((self.host.as_str(), self.port)).await.map_err(|source| {
            ConnectError::Tcp { addr: quote::address(&self.host, self.port), source }
        })?;
        if !self.tls {
            return Ok(Stream::Plain(tcp));
        }
        let tls = tls::connect(tcp, &self.host, policy, alpn, certificate)
            .await
            .map_err(ConnectError::Tls)?;
        Ok(Stream::Tls(Box::new(tls)))
    }
}

fn decode(text: &str) -> Result<String, UrlError> {
    percent_decode_str(text).decode_utf8().map(String::from).map_err(UrlError::Encoding)
}
