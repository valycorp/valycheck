//! TLS for the checks that speak their protocol themselves over TCP (SMTP,
//! Redis, MQTT, WebSocket): tokio-rustls on the ring provider, verifying the
//! server certificate with the platform verifier as the HTTP check's reqwest
//! does, unless the check's policy is `insecure`.
//!
//! This is the crate's one TLS client setup and its one verifier that accepts
//! any certificate, so the `insecure` policy means the same for every check.

use std::{
    fmt, io,
    sync::{Arc, LazyLock},
    time::Duration,
};

use jiff::{SignedDuration, Timestamp};
use rustls::{
    ClientConfig, DigitallySignedStruct, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature},
    pki_types::{CertificateDer, InvalidDnsNameError, ServerName, UnixTime},
};
use rustls_platform_verifier::BuilderVerifierExt;
use tokio::net::TcpStream;
use tokio_rustls::{TlsConnector, client::TlsStream};
use valycheck_core::TlsPolicy;
use x509_cert::{Certificate, der::Decode};

/// The application protocol the client offers in the handshake (ALPN).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Alpn {
    /// None: the protocol is implied by the port (SMTP, Redis, MQTT).
    None,
    /// HTTP/1.1, which a WebSocket upgrade is.
    Http1,
}

/// A TLS configuration, or why it could not be built.
type Config = Result<Arc<ClientConfig>, rustls::Error>;

/// One TLS configuration per ALPN offer and certificate policy, built on
/// first use.
static VERIFYING: LazyLock<Config> = LazyLock::new(|| config(TlsPolicy::Verify, Alpn::None));
static INSECURE: LazyLock<Config> = LazyLock::new(|| config(TlsPolicy::Insecure, Alpn::None));
static VERIFYING_HTTP1: LazyLock<Config> = LazyLock::new(|| config(TlsPolicy::Verify, Alpn::Http1));
static INSECURE_HTTP1: LazyLock<Config> =
    LazyLock::new(|| config(TlsPolicy::Insecure, Alpn::Http1));

/// Why a TLS connection could not be made; its `Display` is the reason the
/// check is down.
#[derive(Debug)]
pub(crate) enum Error {
    /// The client configuration could not be built.
    Setup(rustls::Error),
    /// The host is not a name or address TLS can check a certificate for.
    ServerName { host: String, source: InvalidDnsNameError },
    /// The handshake failed, a rejected certificate included.
    Handshake(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Setup(err) => write!(f, "cannot set up TLS: {err}"),
            Self::ServerName { host, source } => {
                write!(f, "`{host}` is no TLS server name: {source}")
            }
            Self::Handshake(err) => write!(f, "TLS handshake failed: {err}"),
        }
    }
}

impl std::error::Error for Error {}

/// The TLS handshake on `tcp` with `host`, offering `alpn` and checking its
/// certificate as `policy` says. Once the handshake succeeds, the server
/// certificate's expiry is recorded in `seen`, as [`crate::Certificate`]
/// explains.
pub(crate) async fn connect(
    tcp: TcpStream,
    host: &str,
    policy: TlsPolicy,
    alpn: Alpn,
    seen: &mut crate::Certificate,
) -> Result<TlsStream<TcpStream>, Error> {
    let config = match (policy, alpn) {
        (TlsPolicy::Verify, Alpn::None) => &*VERIFYING,
        (TlsPolicy::Insecure, Alpn::None) => &*INSECURE,
        (TlsPolicy::Verify, Alpn::Http1) => &*VERIFYING_HTTP1,
        (TlsPolicy::Insecure, Alpn::Http1) => &*INSECURE_HTTP1,
    };
    let config = config.as_ref().map_err(|err| Error::Setup(err.clone()))?;
    let name = ServerName::try_from(host)
        .map_err(|source| Error::ServerName { host: host.to_owned(), source })?
        .to_owned();
    let tls = TlsConnector::from(Arc::clone(config))
        .connect(name, tcp)
        .await
        .map_err(Error::Handshake)?;
    seen.expires_at = expiry(&tls);
    Ok(tls)
}

/// When the DER-encoded certificate `der` expires; `None` when it does not
/// parse.
pub(crate) fn not_after(der: &[u8]) -> Option<Timestamp> {
    let cert = Certificate::from_der(der).ok()?;
    let since_epoch: Duration = cert.tbs_certificate().validity().not_after.to_unix_duration();
    Timestamp::from_duration(SignedDuration::try_from(since_epoch).ok()?).ok()
}

/// When the server's certificate expires, if it sent one that parses.
fn expiry(tls: &TlsStream<TcpStream>) -> Option<Timestamp> {
    let (_, session) = tls.get_ref();
    session.peer_certificates()?.first().and_then(|cert| not_after(cert))
}

fn config(policy: TlsPolicy, alpn: Alpn) -> Config {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let builder = ClientConfig::builder_with_provider(Arc::clone(&provider))
        .with_safe_default_protocol_versions()?;
    let mut config = match policy {
        TlsPolicy::Verify => builder.with_platform_verifier()?.with_no_client_auth(),
        TlsPolicy::Insecure => builder
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(AnyCertificate(provider)))
            .with_no_client_auth(),
    };
    if alpn == Alpn::Http1 {
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
    }
    Ok(Arc::new(config))
}

/// Accepts any certificate (self-signed, expired, another host's), as the
/// `insecure` policy asks; the handshake's signatures are still checked, so
/// the server holds the certificate's key.
#[derive(Debug)]
struct AnyCertificate(Arc<CryptoProvider>);

impl ServerCertVerifier for AnyCertificate {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, cert, dss, &self.0.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, dss, &self.0.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use jiff::{
        civil::{self, Date},
        tz::Offset,
    };
    use rustls::{ServerConfig, pki_types::PrivatePkcs8KeyDer};
    use tokio::{net::TcpListener, task::JoinHandle};
    use tokio_rustls::{TlsAcceptor, server};

    use super::*;

    /// The day the fixture's self-signed certificate expires, at midnight UTC.
    pub(crate) const NOT_AFTER: Date = civil::date(2100, 1, 2);

    /// [`NOT_AFTER`] as the instant a check records for the fixture's
    /// certificate.
    pub(crate) fn fixture_expiry() -> Timestamp {
        Offset::UTC.to_timestamp(NOT_AFTER.to_datetime(civil::Time::midnight())).unwrap()
    }

    /// A TLS acceptor with a self-signed certificate for 127.0.0.1 that
    /// expires at [`NOT_AFTER`].
    pub(crate) fn acceptor() -> TlsAcceptor {
        let mut params = rcgen::CertificateParams::new(vec!["127.0.0.1".to_owned()]).unwrap();
        params.not_after = rcgen::date_time_ymd(
            NOT_AFTER.year().into(),
            NOT_AFTER.month().try_into().unwrap(),
            NOT_AFTER.day().try_into().unwrap(),
        );
        let key = rcgen::KeyPair::generate().unwrap();
        let cert = params.self_signed(&key).unwrap();
        let config =
            ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(
                    vec![cert.der().clone()],
                    PrivatePkcs8KeyDer::from(key.serialize_der()).into(),
                )
                .unwrap();
        TlsAcceptor::from(Arc::new(config))
    }

    /// Accepts one plain TCP connection on 127.0.0.1 and hands it to `serve`;
    /// yields the address and a handle to what `serve` returns.
    pub(crate) async fn serve_once<F, Fut>(serve: F) -> (String, JoinHandle<Fut::Output>)
    where
        F: FnOnce(TcpStream) -> Fut + Send + 'static,
        Fut: Future<Output: Send> + Send + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let handle = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            serve(tcp).await
        });
        (addr, handle)
    }

    /// Accepts one connection on 127.0.0.1, completes the handshake with
    /// [`acceptor`] and hands the stream to `serve`; yields the address and
    /// a handle to what `serve` returns, or to the default value when the
    /// handshake fails.
    pub(crate) async fn serve_tls_once<F, Fut>(serve: F) -> (String, JoinHandle<Fut::Output>)
    where
        F: FnOnce(server::TlsStream<TcpStream>) -> Fut + Send + 'static,
        Fut: Future<Output: Default + Send> + Send + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let handle = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            match acceptor().accept(tcp).await {
                Ok(tls) => serve(tls).await,
                Err(_) => Fut::Output::default(),
            }
        });
        (addr, handle)
    }
}
