//! The SMTP check: a server that greets with `220` and accepts `EHLO`, over
//! TLS when the check asks for it, all within the check's timeout.
//!
//! It speaks just enough SMTP for that (`EHLO`, `STARTTLS`, `QUIT`), so it
//! needs no client library. Over TLS the certificate is verified as reqwest
//! verifies it (the platform verifier, on ring) unless the check says
//! `certificate = "insecure"`, and its expiry is recorded either way.

use std::{
    fmt, io,
    net::{IpAddr, SocketAddr},
    sync::{Arc, LazyLock},
    time::Instant,
};

use jiff::Timestamp;
use rustls::{
    ClientConfig, DigitallySignedStruct, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature},
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use rustls_platform_verifier::BuilderVerifierExt;
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    net::TcpStream,
    time,
};
use tokio_rustls::{TlsConnector, client::TlsStream};
use valycheck_core::{Outcome, SmtpCheck, SmtpTls, TlsPolicy, Verdict, cert_expires_after};

use crate::{down, not_after};

/// The `EHLO` command for a connection from `local`. The client has no
/// domain name of its own, so it gives its address as a literal, as RFC 5321
/// asks; servers may reject a bare `localhost`.
fn ehlo_command(local: io::Result<SocketAddr>) -> String {
    match local.map(|addr| addr.ip().to_canonical()) {
        Ok(IpAddr::V4(ip)) => format!("EHLO [{ip}]"),
        Ok(IpAddr::V6(ip)) => format!("EHLO [IPv6:{ip}]"),
        Err(_) => "EHLO localhost".to_owned(),
    }
}

/// The longest reply line read; a longer one is cut there. SMTP allows 512.
const MAX_LINE: u64 = 1024;

/// The most lines one reply may have.
const MAX_LINES: usize = 100;

/// One TLS configuration per certificate policy, built on first use.
static VERIFYING: LazyLock<Result<Arc<ClientConfig>, String>> =
    LazyLock::new(|| tls_config(TlsPolicy::Verify));
static INSECURE: LazyLock<Result<Arc<ClientConfig>, String>> =
    LazyLock::new(|| tls_config(TlsPolicy::Insecure));

/// Talks to the check's server and judges what it found.
pub(crate) async fn run(check: &SmtpCheck) -> Outcome {
    let timeout = check.timeout.as_duration();
    let start = Instant::now();
    match time::timeout(timeout, session(check)).await {
        Ok(Ok(cert_expires_at)) => judge(check, start, cert_expires_at, Timestamp::now()),
        Ok(Err(reason)) => down(reason),
        Err(_elapsed) => down(format!("timed out after {timeout:?}")),
    }
}

/// The outcome of a conversation that went through: up unless the check's
/// `min_cert_days` is not met, measured from `now`.
fn judge(
    check: &SmtpCheck,
    start: Instant,
    cert_expires_at: Option<Timestamp>,
    now: Timestamp,
) -> Outcome {
    let verdict =
        match check.min_cert_days.map(|days| cert_expires_after(cert_expires_at, days, now)) {
            Some(Err(reason)) => Verdict::Down { reason },
            None | Some(Ok(())) => Verdict::Up,
        };
    Outcome { verdict, latency: Some(start.elapsed()), cert_expires_at }
}

/// The whole conversation; it yields when the certificate expires, over
/// TLS. The error is the reason the check is down.
async fn session(check: &SmtpCheck) -> Result<Option<Timestamp>, String> {
    let (host, port) = (check.host.as_str(), check.port());
    let tcp = TcpStream::connect((host, port))
        .await
        .map_err(|e| format!("connecting to {host}:{port} failed: {e}"))?;
    let ehlo = ehlo_command(tcp.local_addr());
    match check.tls {
        SmtpTls::None => {
            let mut conn = BufReader::new(tcp);
            hello(&mut conn, &ehlo).await?;
            quit(&mut conn).await;
            Ok(None)
        }
        SmtpTls::Tls => {
            let tls = handshake(tcp, check).await?;
            let expires_at = expiry(&tls);
            let mut conn = BufReader::new(tls);
            hello(&mut conn, &ehlo).await?;
            quit(&mut conn).await;
            Ok(expires_at)
        }
        SmtpTls::Starttls => {
            let mut conn = BufReader::new(tcp);
            let reply = hello(&mut conn, &ehlo).await?;
            if !reply.offers("STARTTLS") {
                return Err("the server does not offer STARTTLS".to_owned());
            }
            command(&mut conn, "STARTTLS", 220).await?;
            // Anything already sent would be read as if it came over TLS.
            nothing_buffered(&conn, "STARTTLS reply")?;
            let tls = handshake(conn.into_inner(), check).await?;
            let expires_at = expiry(&tls);
            let mut conn = BufReader::new(tls);
            command(&mut conn, &ehlo, 250).await?;
            quit(&mut conn).await;
            Ok(expires_at)
        }
    }
}

/// Reads the greeting, which must be `220`, and says `EHLO`; yields the
/// `EHLO` reply.
async fn hello<S: AsyncRead + AsyncWrite + Unpin>(
    conn: &mut BufReader<S>,
    ehlo: &str,
) -> Result<Reply, String> {
    expect(read_reply(conn, "greeting").await?, 220, "greeting")?;
    // A reply already sent would be read as the answer to `EHLO`.
    nothing_buffered(conn, "greeting")?;
    command(conn, ehlo, 250).await
}

/// Fails when the server sent more than the reply read last, `after`: a
/// server may not speak before it is spoken to.
fn nothing_buffered<S: AsyncRead>(conn: &BufReader<S>, after: &str) -> Result<(), String> {
    if conn.buffer().is_empty() {
        Ok(())
    } else {
        Err(format!("the server sent data after its {after}"))
    }
}

/// Says `QUIT` without waiting for the reply: the server has already
/// answered all the check asks of it, so a server slow to answer `QUIT` must
/// not turn a passed check into a timeout.
async fn quit<S: AsyncRead + AsyncWrite + Unpin>(conn: &mut BufReader<S>) {
    let _ = send(conn, "QUIT").await;
}

/// Sends `line` and reads the reply, whose code must be `want`.
async fn command<S: AsyncRead + AsyncWrite + Unpin>(
    conn: &mut BufReader<S>,
    line: &str,
    want: u16,
) -> Result<Reply, String> {
    let name = line.split(' ').next().unwrap_or(line);
    send(conn, line).await?;
    let what = format!("{name} reply");
    expect(read_reply(conn, &what).await?, want, &what)
}

async fn send<S: AsyncRead + AsyncWrite + Unpin>(
    conn: &mut BufReader<S>,
    line: &str,
) -> Result<(), String> {
    let name = line.split(' ').next().unwrap_or(line);
    let stream = conn.get_mut();
    let sent = async {
        stream.write_all(format!("{line}\r\n").as_bytes()).await?;
        stream.flush().await
    };
    sent.await.map_err(|e| format!("sending {name} failed: {e}"))
}

/// `reply` when its code is `want`.
fn expect(reply: Reply, want: u16, what: &str) -> Result<Reply, String> {
    if reply.code == want { Ok(reply) } else { Err(format!("unexpected {what} `{reply}`")) }
}

/// A server reply: its code and the text of each of its lines.
#[derive(Debug, PartialEq, Eq)]
struct Reply {
    code: u16,
    lines: Vec<String>,
}

impl Reply {
    /// Whether an `EHLO` reply lists `extension`. Its first line is the
    /// server's name, not an extension.
    fn offers(&self, extension: &str) -> bool {
        self.lines.iter().skip(1).any(|line| {
            line.split_whitespace().next().is_some_and(|word| word.eq_ignore_ascii_case(extension))
        })
    }
}

impl fmt::Display for Reply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.lines.first().map(String::as_str) {
            None | Some("") => write!(f, "{}", self.code),
            Some(text) => write!(f, "{} {text}", self.code),
        }
    }
}

/// Reads one reply, all its lines (`250-...` continues, `250 ...` ends);
/// `what` names it in errors.
async fn read_reply<S: AsyncRead + Unpin>(
    conn: &mut BufReader<S>,
    what: &str,
) -> Result<Reply, String> {
    let mut code = None;
    let mut lines = Vec::new();
    loop {
        if lines.len() >= MAX_LINES {
            return Err(format!("the {what} is longer than {MAX_LINES} lines"));
        }
        let mut raw = Vec::new();
        (&mut *conn)
            .take(MAX_LINE)
            .read_until(b'\n', &mut raw)
            .await
            .map_err(|e| format!("reading the {what} failed: {e}"))?;
        if raw.is_empty() {
            return Err(format!("the server closed the connection before its {what}"));
        }
        let Some(line) = raw.strip_suffix(b"\n") else {
            let partial = String::from_utf8_lossy(&raw);
            return Err(format!("incomplete {what} `{}`", partial.trim_end()));
        };
        let line = String::from_utf8_lossy(line.strip_suffix(b"\r").unwrap_or(line));
        let malformed = || format!("malformed {what} `{line}`");
        let (this, more, text) = parse_line(&line).ok_or_else(malformed)?;
        if *code.get_or_insert(this) != this {
            return Err(malformed());
        }
        lines.push(text.to_owned());
        if !more {
            return Ok(Reply { code: this, lines });
        }
    }
}

/// A reply line's code, whether more lines follow, and its text.
fn parse_line(line: &str) -> Option<(u16, bool, &str)> {
    let digits = line.get(..3).filter(|d| d.bytes().all(|b| b.is_ascii_digit()))?;
    let code = digits.parse().ok()?;
    match line.as_bytes().get(3) {
        Some(b'-') => Some((code, true, line.get(4..)?)),
        Some(b' ') => Some((code, false, line.get(4..)?)),
        None => Some((code, false, "")),
        Some(_) => None,
    }
}

/// The TLS handshake on `tcp`, checking the certificate as the check's
/// policy says.
async fn handshake(tcp: TcpStream, check: &SmtpCheck) -> Result<TlsStream<TcpStream>, String> {
    let config = match check.certificate {
        TlsPolicy::Verify => &*VERIFYING,
        TlsPolicy::Insecure => &*INSECURE,
    };
    let config = config.as_ref().map_err(|e| format!("cannot set up TLS: {e}"))?;
    let name = ServerName::try_from(check.host.as_str())
        .map_err(|e| format!("`{}` is no TLS server name: {e}", check.host))?
        .to_owned();
    TlsConnector::from(Arc::clone(config))
        .connect(name, tcp)
        .await
        .map_err(|e| format!("TLS handshake failed: {e}"))
}

/// When the server's certificate expires, if it sent one that parses.
fn expiry(tls: &TlsStream<TcpStream>) -> Option<Timestamp> {
    let (_, session) = tls.get_ref();
    session.peer_certificates()?.first().and_then(|cert| not_after(cert))
}

fn tls_config(policy: TlsPolicy) -> Result<Arc<ClientConfig>, String> {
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

/// Accepts any certificate (self-signed, expired, another host's), as
/// `certificate = "insecure"` asks; the handshake's signatures are still
/// checked, so the server holds the certificate's key.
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
mod tests {
    use rustls::{ServerConfig, pki_types::PrivatePkcs8KeyDer};
    use tokio::{net::TcpListener, task::JoinHandle};
    use tokio_rustls::TlsAcceptor;

    use super::*;
    use crate::tests::reason;

    /// How the fixture server answers.
    #[derive(Clone, Copy)]
    struct Fixture {
        /// Sent on connecting (after the handshake, with implicit TLS).
        greeting: &'static str,
        /// The reply to `EHLO` before TLS; with STARTTLS offered, the
        /// fixture adds it.
        ehlo: &'static str,
        /// Whether `EHLO` offers STARTTLS before TLS.
        offer_starttls: bool,
        /// The reply to `STARTTLS`; a `220` starts the handshake.
        starttls: &'static str,
        /// Whether the connection is TLS from the start.
        implicit_tls: bool,
        /// Whether `QUIT` is answered; when not, the connection hangs.
        answer_quit: bool,
    }

    const EHLO: &str = "250-fixture.test\r\n250 8BITMIME\r\n";
    const EHLO_STARTTLS: &str = "250-fixture.test\r\n250-STARTTLS\r\n250 8BITMIME\r\n";

    const PLAIN: Fixture = Fixture {
        greeting: "220 fixture.test ESMTP\r\n",
        ehlo: EHLO,
        offer_starttls: false,
        starttls: "502 no\r\n",
        implicit_tls: false,
        answer_quit: true,
    };
    const STARTTLS: Fixture =
        Fixture { offer_starttls: true, starttls: "220 go ahead\r\n", ..PLAIN };
    const IMPLICIT: Fixture = Fixture { implicit_tls: true, ..PLAIN };

    /// When the fixture's self-signed certificate expires.
    const NOT_AFTER: &str = "2100-01-02T00:00:00Z";

    /// A TLS acceptor with a self-signed certificate for 127.0.0.1 that
    /// expires at [`NOT_AFTER`].
    fn acceptor() -> TlsAcceptor {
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

    /// Serves one connection as `fixture` says; the handle yields the
    /// command lines it received.
    async fn serve(fixture: Fixture) -> (u16, JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut seen = Vec::new();
            if fixture.implicit_tls {
                if let Ok(tls) = acceptor().accept(tcp).await {
                    converse(tls, fixture, Phase::Implicit, &mut seen).await;
                }
            } else if let Some(tcp) = converse(tcp, fixture, Phase::Plain, &mut seen).await
                && let Ok(tls) = acceptor().accept(tcp).await
            {
                converse(tls, fixture, Phase::Upgraded, &mut seen).await;
            }
            seen
        });
        (port, handle)
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Phase {
        Plain,
        Upgraded,
        Implicit,
    }

    /// Talks SMTP on `stream` until `QUIT` or the client leaves, logging
    /// each command in `seen`; yields the stream when the client starts TLS.
    async fn converse<S: AsyncRead + AsyncWrite + Unpin>(
        stream: S,
        fixture: Fixture,
        phase: Phase,
        seen: &mut Vec<String>,
    ) -> Option<S> {
        let mut conn = BufReader::new(stream);
        if phase != Phase::Upgraded {
            conn.get_mut().write_all(fixture.greeting.as_bytes()).await.ok()?;
        }
        loop {
            let mut line = String::new();
            if conn.read_line(&mut line).await.ok()? == 0 {
                return None;
            }
            let line = line.trim_end().to_owned();
            let verb = line.split(' ').next().unwrap_or_default().to_ascii_uppercase();
            seen.push(line);
            let reply = match verb.as_str() {
                "EHLO" if phase == Phase::Plain && fixture.offer_starttls => EHLO_STARTTLS,
                "EHLO" if phase == Phase::Plain => fixture.ehlo,
                "EHLO" => EHLO,
                "STARTTLS" if phase == Phase::Plain => {
                    conn.get_mut().write_all(fixture.starttls.as_bytes()).await.ok()?;
                    if fixture.starttls.starts_with("220") {
                        return Some(conn.into_inner());
                    }
                    continue;
                }
                "QUIT" if !fixture.answer_quit => std::future::pending().await,
                "QUIT" => {
                    conn.get_mut().write_all(b"221 bye\r\n").await.ok()?;
                    return None;
                }
                _ => "502 unknown command\r\n",
            };
            conn.get_mut().write_all(reply.as_bytes()).await.ok()?;
        }
    }

    fn check(port: u16, tls: SmtpTls) -> SmtpCheck {
        SmtpCheck {
            host: "127.0.0.1".to_owned(),
            port: Some(port),
            tls,
            certificate: TlsPolicy::Insecure,
            min_cert_days: None,
            timeout: "2s".parse().unwrap(),
        }
    }

    #[test]
    fn ehlo_gives_the_local_address_as_a_literal() {
        let v4: SocketAddr = "192.0.2.7:4000".parse().unwrap();
        assert_eq!(ehlo_command(Ok(v4)), "EHLO [192.0.2.7]");
        let v6: SocketAddr = "[2001:db8::1]:4000".parse().unwrap();
        assert_eq!(ehlo_command(Ok(v6)), "EHLO [IPv6:2001:db8::1]");
        let mapped: SocketAddr = "[::ffff:192.0.2.7]:4000".parse().unwrap();
        assert_eq!(ehlo_command(Ok(mapped)), "EHLO [192.0.2.7]");
        assert_eq!(ehlo_command(Err(io::ErrorKind::Other.into())), "EHLO localhost");
    }

    fn fixture_expiry() -> Timestamp {
        NOT_AFTER.parse().unwrap()
    }

    #[tokio::test]
    async fn a_plain_greeting_and_ehlo_is_up() {
        let (port, seen) = serve(PLAIN).await;
        let outcome = run(&check(port, SmtpTls::None)).await;
        assert_eq!(outcome.verdict, Verdict::Up, "{outcome:?}");
        assert!(outcome.latency.is_some());
        assert_eq!(outcome.cert_expires_at, None);
        assert_eq!(seen.await.unwrap(), ["EHLO [127.0.0.1]", "QUIT"]);
    }

    #[tokio::test]
    async fn an_unanswered_quit_does_not_matter() {
        let (port, _) = serve(Fixture { answer_quit: false, ..IMPLICIT }).await;
        let quick = SmtpCheck { timeout: "1s".parse().unwrap(), ..check(port, SmtpTls::Tls) };
        let outcome = run(&quick).await;
        assert_eq!(outcome.verdict, Verdict::Up, "{outcome:?}");
        assert_eq!(outcome.cert_expires_at, Some(fixture_expiry()));
    }

    #[tokio::test]
    async fn a_multi_line_greeting_is_one_reply() {
        let (port, _) =
            serve(Fixture { greeting: "220-fixture.test ESMTP\r\n220 welcome\r\n", ..PLAIN }).await;
        assert_eq!(run(&check(port, SmtpTls::None)).await.verdict, Verdict::Up);
    }

    #[tokio::test]
    async fn starttls_upgrades_and_records_the_certificate() {
        let (port, seen) = serve(STARTTLS).await;
        let outcome = run(&check(port, SmtpTls::Starttls)).await;
        assert_eq!(outcome.verdict, Verdict::Up, "{outcome:?}");
        assert_eq!(outcome.cert_expires_at, Some(fixture_expiry()));
        assert_eq!(
            seen.await.unwrap(),
            ["EHLO [127.0.0.1]", "STARTTLS", "EHLO [127.0.0.1]", "QUIT"]
        );
    }

    #[tokio::test]
    async fn implicit_tls_records_the_certificate() {
        let (port, seen) = serve(IMPLICIT).await;
        let outcome = run(&check(port, SmtpTls::Tls)).await;
        assert_eq!(outcome.verdict, Verdict::Up, "{outcome:?}");
        assert_eq!(outcome.cert_expires_at, Some(fixture_expiry()));
        assert_eq!(seen.await.unwrap(), ["EHLO [127.0.0.1]", "QUIT"]);
    }

    #[tokio::test]
    async fn min_cert_days_fails_a_certificate_expiring_sooner() {
        let (port, _) = serve(STARTTLS).await;
        let outcome =
            run(&SmtpCheck { min_cert_days: Some(40_000), ..check(port, SmtpTls::Starttls) }).await;
        assert_eq!(
            reason(&outcome),
            "certificate expires at 2100-01-02T00:00:00Z, less than 40000 days away"
        );
        assert_eq!(
            outcome.cert_expires_at,
            Some(fixture_expiry()),
            "a failed check keeps the expiry"
        );
        assert!(outcome.latency.is_some());
    }

    #[test]
    fn min_cert_days_measures_from_now() {
        let check = SmtpCheck { min_cert_days: Some(14), ..check(25, SmtpTls::Tls) };
        let now: Timestamp = "2099-12-20T00:00:00Z".parse().unwrap();
        let outcome = judge(&check, Instant::now(), Some(fixture_expiry()), now);
        assert!(reason(&outcome).ends_with("less than 14 days away"), "{outcome:?}");
        let earlier: Timestamp = "2099-12-01T00:00:00Z".parse().unwrap();
        assert_eq!(
            judge(&check, Instant::now(), Some(fixture_expiry()), earlier).verdict,
            Verdict::Up
        );
        assert_eq!(reason(&judge(&check, Instant::now(), None, now)), "no TLS certificate");
    }

    #[tokio::test]
    async fn the_verify_policy_rejects_a_self_signed_certificate() {
        for (fixture, tls) in [(STARTTLS, SmtpTls::Starttls), (IMPLICIT, SmtpTls::Tls)] {
            let (port, _) = serve(fixture).await;
            let check = SmtpCheck { certificate: TlsPolicy::Verify, ..check(port, tls) };
            let outcome = run(&check).await;
            let reason = reason(&outcome);
            assert!(reason.starts_with("TLS handshake failed: "), "{reason}");
            assert!(reason.contains("certificate"), "{reason}");
            assert_eq!(outcome.cert_expires_at, None);
        }
    }

    #[tokio::test]
    async fn starttls_must_be_offered_and_accepted() {
        let (port, seen) = serve(PLAIN).await;
        let outcome = run(&check(port, SmtpTls::Starttls)).await;
        assert_eq!(reason(&outcome), "the server does not offer STARTTLS");
        assert_eq!(seen.await.unwrap(), ["EHLO [127.0.0.1]"]);

        let (port, _) =
            serve(Fixture { starttls: "454 4.7.0 TLS not available\r\n", ..STARTTLS }).await;
        let outcome = run(&check(port, SmtpTls::Starttls)).await;
        assert_eq!(reason(&outcome), "unexpected STARTTLS reply `454 4.7.0 TLS not available`");
    }

    /// Lines sent along with the STARTTLS reply would otherwise be read as
    /// if they came over TLS (CVE-2011-0411). TCP keeps no write boundaries,
    /// so the extra line may also arrive later and break the handshake: down
    /// either way.
    #[tokio::test]
    async fn data_after_the_starttls_reply_is_refused() {
        let fixture = Fixture { starttls: "220 go ahead\r\n250 injected\r\n", ..STARTTLS };
        let (port, _) = serve(fixture).await;
        let outcome = run(&check(port, SmtpTls::Starttls)).await;
        assert_ne!(outcome.verdict, Verdict::Up);
    }

    #[tokio::test]
    async fn data_buffered_after_a_reply_is_refused() {
        let mut conn = BufReader::new(&b"220 go ahead\r\n250 injected\r\n"[..]);
        read_reply(&mut conn, "STARTTLS reply").await.unwrap();
        let err = nothing_buffered(&conn, "STARTTLS reply").unwrap_err();
        assert_eq!(err, "the server sent data after its STARTTLS reply");
        read_reply(&mut conn, "next reply").await.unwrap();
        assert_eq!(nothing_buffered(&conn, "next reply"), Ok(()));
    }

    #[tokio::test]
    async fn a_refusing_server_is_down_with_its_reply() {
        let (port, _) = serve(Fixture { greeting: "554 5.3.2 no service here\r\n", ..PLAIN }).await;
        let outcome = run(&check(port, SmtpTls::None)).await;
        assert_eq!(reason(&outcome), "unexpected greeting `554 5.3.2 no service here`");

        let (port, _) = serve(Fixture { ehlo: "550 go away\r\n", ..PLAIN }).await;
        let outcome = run(&check(port, SmtpTls::None)).await;
        assert_eq!(reason(&outcome), "unexpected EHLO reply `550 go away`");
    }

    #[tokio::test]
    async fn a_garbled_or_missing_greeting_is_down() {
        for (greeting, expected) in [
            ("hello\r\n", "malformed greeting `hello`"),
            ("220-a\r\n250 b\r\n", "malformed greeting `250 b`"),
            ("220 cut", "incomplete greeting `220 cut`"),
            ("", "the server closed the connection before its greeting"),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            tokio::spawn(async move {
                let (mut tcp, _) = listener.accept().await.unwrap();
                tcp.write_all(greeting.as_bytes()).await.unwrap();
            });
            let outcome = run(&check(port, SmtpTls::None)).await;
            assert_eq!(reason(&outcome), expected, "{greeting:?}");
        }
    }

    #[tokio::test]
    async fn a_silent_server_times_out_and_a_closed_port_is_down() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let quick = SmtpCheck { timeout: "300ms".parse().unwrap(), ..check(port, SmtpTls::None) };
        assert_eq!(reason(&run(&quick).await), "timed out after 300ms");
        drop(listener);
        let outcome = run(&quick).await;
        let expected = format!("connecting to 127.0.0.1:{port} failed");
        assert!(reason(&outcome).starts_with(&expected), "{outcome:?}");
    }

    #[test]
    fn reply_lines_parse() {
        assert_eq!(parse_line("250-STARTTLS"), Some((250, true, "STARTTLS")));
        assert_eq!(parse_line("250 OK"), Some((250, false, "OK")));
        assert_eq!(parse_line("250"), Some((250, false, "")));
        assert_eq!(parse_line("250é"), None);
        assert_eq!(parse_line("25"), None);
        assert_eq!(parse_line("2x0 OK"), None);
        assert_eq!(parse_line("250_OK"), None);
        let ehlo = Reply { code: 250, lines: vec!["starttls.test".into(), "starttls".into()] };
        assert!(ehlo.offers("STARTTLS"));
        let name_only = Reply { code: 250, lines: vec!["STARTTLS".into(), "SIZE 1".into()] };
        assert!(!name_only.offers("STARTTLS"));
        assert_eq!(Reply { code: 221, lines: vec![String::new()] }.to_string(), "221");
    }
}
