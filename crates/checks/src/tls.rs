//! TLS for the checks that speak their protocol themselves over TCP (SMTP,
//! Redis, MQTT): tokio-rustls on the ring provider, verifying the server
//! certificate with the platform verifier as the HTTP check's reqwest does,
//! unless the check's policy is `insecure`.

use std::sync::{Arc, LazyLock};

use jiff::Timestamp;
use rustls::{
    ClientConfig, DigitallySignedStruct, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature},
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use rustls_platform_verifier::BuilderVerifierExt;
use tokio::net::TcpStream;
use tokio_rustls::{TlsConnector, client::TlsStream};
use valycheck_core::TlsPolicy;

use crate::not_after;

/// One TLS configuration per certificate policy, built on first use.
static VERIFYING: LazyLock<Result<Arc<ClientConfig>, String>> =
    LazyLock::new(|| config(TlsPolicy::Verify));
static INSECURE: LazyLock<Result<Arc<ClientConfig>, String>> =
    LazyLock::new(|| config(TlsPolicy::Insecure));

/// The TLS handshake on `tcp` with `host`, checking its certificate as
/// `policy` says. The error is the reason the check is down.
pub(crate) async fn connect(
    tcp: TcpStream,
    host: &str,
    policy: TlsPolicy,
) -> Result<TlsStream<TcpStream>, String> {
    let config = match policy {
        TlsPolicy::Verify => &*VERIFYING,
        TlsPolicy::Insecure => &*INSECURE,
    };
    let config = config.as_ref().map_err(|e| format!("cannot set up TLS: {e}"))?;
    let name = ServerName::try_from(host)
        .map_err(|e| format!("`{host}` is no TLS server name: {e}"))?
        .to_owned();
    TlsConnector::from(Arc::clone(config))
        .connect(name, tcp)
        .await
        .map_err(|e| format!("TLS handshake failed: {e}"))
}

/// When the server's certificate expires, if it sent one that parses.
pub(crate) fn expiry(tls: &TlsStream<TcpStream>) -> Option<Timestamp> {
    let (_, session) = tls.get_ref();
    session.peer_certificates()?.first().and_then(|cert| not_after(cert))
}

fn config(policy: TlsPolicy) -> Result<Arc<ClientConfig>, String> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let builder = ClientConfig::builder_with_provider(Arc::clone(&provider))
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?;
    let config = match policy {
        TlsPolicy::Verify => {
            builder.with_platform_verifier().map_err(|e| e.to_string())?.with_no_client_auth()
        }
        TlsPolicy::Insecure => builder
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(AnyCertificate(provider)))
            .with_no_client_auth(),
    };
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
    use rustls::{ServerConfig, pki_types::PrivatePkcs8KeyDer};
    use tokio_rustls::TlsAcceptor;

    use super::*;

    /// When the fixture's self-signed certificate expires.
    pub(crate) const NOT_AFTER: &str = "2100-01-02T00:00:00Z";

    /// A TLS acceptor with a self-signed certificate for 127.0.0.1 that
    /// expires at [`NOT_AFTER`].
    pub(crate) fn acceptor() -> TlsAcceptor {
        let mut params = rcgen::CertificateParams::new(vec!["127.0.0.1".to_owned()]).unwrap();
        params.not_after = rcgen::date_time_ymd(2100, 1, 2);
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
}
