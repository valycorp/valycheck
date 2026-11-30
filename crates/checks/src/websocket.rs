//! The WebSocket check: the upgrade handshake on a fresh connection then,
//! when the check asks for it, one text message sent and one reply read.
//!
//! TLS (`wss://`) is set up here with tokio-rustls on the ring provider,
//! verifying with the platform verifier as the HTTP check's reqwest does, so
//! the server certificate's expiry is seen as the HTTP check sees it.
//! tungstenite only speaks the WebSocket protocol over the stream. The
//! check's headers are parsed as the HTTP check parses its own and added to
//! the upgrade request; their values never reach a down reason. Messages
//! are capped at [`MAX_BODY`]; the check's timeout covers everything from
//! the TCP connect to the reply.

use std::{
    sync::{Arc, LazyLock},
    time::Instant,
};

use futures_util::{SinkExt, StreamExt};
use jiff::Timestamp;
use rustls::{
    ClientConfig, DigitallySignedStruct, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::WebPkiSupportedAlgorithms,
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::TcpStream,
    time,
};
use tokio_rustls::TlsConnector;
use tokio_tungstenite::{
    WebSocketStream, client_async_with_config,
    tungstenite::{
        self, Message,
        client::IntoClientRequest,
        protocol::{CloseFrame, WebSocketConfig},
    },
};
use url::Url;
use valycheck_core::{Outcome, TlsPolicy, Verdict, WebSocketCheck};

use crate::{
    down,
    http::{MAX_BODY, header_map},
    not_after,
};

/// The most characters of a reply a down reason quotes.
const MAX_SHOWN: usize = 100;

/// One TLS configuration per policy, built on first use and shared.
static VERIFYING: LazyLock<Result<Arc<ClientConfig>, String>> =
    LazyLock::new(|| tls_config(TlsPolicy::Verify));
static INSECURE: LazyLock<Result<Arc<ClientConfig>, String>> =
    LazyLock::new(|| tls_config(TlsPolicy::Insecure));

/// Where the URL points.
struct Target {
    /// The URL as parsed, so a Unicode host name is in its Punycode form.
    url: Url,
    host: String,
    port: u16,
    tls: bool,
}

/// Connects to the check's URL, upgrades and, when asked, exchanges one
/// message.
pub(crate) async fn run(check: &WebSocketCheck) -> Outcome {
    let target = match target(&check.url) {
        Ok(target) => target,
        Err(reason) => return down(format!("invalid WebSocket URL: {reason}")),
    };
    let timeout = check.timeout.as_duration();
    let start = Instant::now();
    // Set once TLS is up, so a check that fails after it still reports the
    // certificate's expiry, as the HTTP check does.
    let mut cert_expires_at = None;
    let verdict = match time::timeout(timeout, session(check, &target, &mut cert_expires_at)).await
    {
        Ok(Ok(())) => Verdict::Up,
        Ok(Err(reason)) => Verdict::Down { reason },
        Err(_elapsed) => Verdict::Down { reason: format!("timed out after {timeout:?}") },
    };
    let latency = (verdict == Verdict::Up).then(|| start.elapsed());
    Outcome { verdict, latency, cert_expires_at }
}

fn target(url: &str) -> Result<Target, String> {
    let url = Url::parse(url).map_err(|e| e.to_string())?;
    let tls = match url.scheme() {
        "ws" => false,
        "wss" => true,
        other => return Err(format!("the scheme must be ws or wss, not {other}")),
    };
    let host = url.host_str().filter(|h| !h.is_empty()).ok_or("no host")?;
    let port = url.port_or_known_default().ok_or("no port")?;
    let host = host.trim_start_matches('[').trim_end_matches(']').to_owned();
    Ok(Target { url, host, port, tls })
}

/// Connects, over TLS for `wss://`, and runs the exchange, setting
/// `cert_expires_at` to the server certificate's expiry once TLS is up.
async fn session(
    check: &WebSocketCheck,
    target: &Target,
    cert_expires_at: &mut Option<Timestamp>,
) -> Result<(), String> {
    let host = target.host.as_str();
    let tcp = TcpStream::connect((host, target.port))
        .await
        .map_err(|e| format!("connecting to {host}:{} failed: {e}", target.port))?;
    if !target.tls {
        return exchange(check, &target.url, tcp).await;
    }
    let config = match check.tls {
        TlsPolicy::Verify => &*VERIFYING,
        TlsPolicy::Insecure => &*INSECURE,
    };
    let config = config.as_ref().map_err(|e| format!("cannot set up TLS: {e}"))?;
    let name = ServerName::try_from(host.to_owned())
        .map_err(|e| format!("`{host}` is not a TLS server name: {e}"))?;
    let tls = TlsConnector::from(Arc::clone(config))
        .connect(name, tcp)
        .await
        .map_err(|e| format!("TLS handshake failed: {e}"))?;
    *cert_expires_at =
        tls.get_ref().1.peer_certificates().and_then(<[_]>::first).and_then(|der| not_after(der));
    exchange(check, &target.url, tls).await
}

/// The upgrade handshake on `stream`, then the message and the reply the
/// check asks for.
async fn exchange<S>(check: &WebSocketCheck, url: &Url, stream: S) -> Result<(), String>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut request =
        url.as_str().into_client_request().map_err(|e| format!("invalid upgrade request: {e}"))?;
    // Replaces a header the request already has (`Host`); `check_rules`
    // keeps the handshake's own out.
    request.headers_mut().extend(header_map(&check.headers)?);
    let config =
        WebSocketConfig::default().max_message_size(Some(MAX_BODY)).max_frame_size(Some(MAX_BODY));
    let (mut ws, _response) =
        client_async_with_config(request, stream, Some(config)).await.map_err(handshake_failed)?;
    if let Some(text) = &check.send {
        ws.send(Message::text(text.as_str()))
            .await
            .map_err(|e| format!("sending the message failed: {e}"))?;
    }
    if let Some(expected) = &check.expect {
        let reply = first_reply(&mut ws).await?;
        if !reply.contains(expected.as_str()) {
            return Err(format!("the reply `{}` does not contain `{expected}`", shown(&reply)));
        }
    }
    // The check has passed: a server that drops the connection without
    // answering the close frame does not change that.
    let _ = ws.close(None).await;
    Ok(())
}

fn handshake_failed(err: tungstenite::Error) -> String {
    match err {
        tungstenite::Error::Http(response) => {
            format!("the server answered {} instead of switching protocols", response.status())
        }
        err => format!("the WebSocket handshake failed: {err}"),
    }
}

/// The first text or binary message (binary read as UTF-8, lossily);
/// pings and pongs are skipped.
async fn first_reply<S>(ws: &mut WebSocketStream<S>) -> Result<String, String>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    while let Some(message) = ws.next().await {
        match message.map_err(|e| format!("reading the reply failed: {e}"))? {
            Message::Text(text) => return Ok(text.as_str().to_owned()),
            Message::Binary(data) => return Ok(String::from_utf8_lossy(&data).into_owned()),
            Message::Close(frame) => return Err(closed(frame.as_ref())),
            Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => {}
        }
    }
    Err(closed(None))
}

fn closed(frame: Option<&CloseFrame>) -> String {
    let reason = "the server closed the connection before replying";
    match frame {
        Some(frame) if frame.reason.is_empty() => format!("{reason} (code {})", frame.code),
        Some(frame) => format!("{reason} (code {}: {})", frame.code, shown(&frame.reason)),
        None => reason.to_owned(),
    }
}

/// `text` cut to [`MAX_SHOWN`] characters, marked with `…` when cut.
fn shown(text: &str) -> String {
    match text.char_indices().nth(MAX_SHOWN) {
        Some((end, _)) => format!("{}…", text.get(..end).unwrap_or(text)),
        None => text.to_owned(),
    }
}

fn tls_config(policy: TlsPolicy) -> Result<Arc<ClientConfig>, String> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let verifier: Arc<dyn ServerCertVerifier> = match policy {
        TlsPolicy::Verify => Arc::new(
            rustls_platform_verifier::Verifier::new(Arc::clone(&provider))
                .map_err(|e| e.to_string())?,
        ),
        TlsPolicy::Insecure => Arc::new(AcceptAnyCert(provider.signature_verification_algorithms)),
    };
    let mut config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    // The upgrade is an HTTP/1.1 request.
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(config))
}

/// The `insecure` policy: any certificate is accepted (self-signed,
/// expired, another host's), though the handshake signatures are still
/// checked against it.
#[derive(Debug)]
struct AcceptAnyCert(WebPkiSupportedAlgorithms);

impl ServerCertVerifier for AcceptAnyCert {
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
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.0)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.0)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.supported_schemes()
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::BTreeMap,
        net::SocketAddr,
        sync::atomic::{AtomicBool, Ordering},
        time::Duration,
    };

    use axum::{
        Router,
        extract::ws::{self, WebSocket, WebSocketUpgrade},
        http::{HeaderMap, StatusCode},
        response::IntoResponse,
        routing::get,
    };
    use tokio::net::TcpListener;
    use valycheck_core::Interval;

    use super::*;
    use crate::{
        http::tests::{NOT_AFTER, serve_tls_app},
        tests::reason,
    };

    /// Set by the `/hello` route once a check's close frame arrived.
    static CLOSED_CLEANLY: AtomicBool = AtomicBool::new(false);

    /// `/echo` echoes data messages, `/hello` greets first, `/close` closes
    /// at once with a reason, `/silent` never says anything, `/plain` is
    /// an ordinary page that does not upgrade and `/auth` upgrades only a
    /// request with `Authorization: Bearer t0ken`, then sends the
    /// `X-Probe` and `Host` it saw.
    fn app() -> Router {
        Router::new()
            .route("/auth", get(auth))
            .route("/echo", get(|ws: WebSocketUpgrade| async move { ws.on_upgrade(echo) }))
            .route("/hello", get(|ws: WebSocketUpgrade| async move { ws.on_upgrade(hello) }))
            .route("/close", get(|ws: WebSocketUpgrade| async move { ws.on_upgrade(close) }))
            .route("/silent", get(|ws: WebSocketUpgrade| async move { ws.on_upgrade(silent) }))
            .route("/plain", get(|| async { (StatusCode::OK, "not a socket") }))
    }

    async fn auth(headers: HeaderMap, ws: WebSocketUpgrade) -> axum::response::Response {
        let seen = |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).map(str::to_owned);
        if seen("authorization").as_deref() != Some("Bearer t0ken") {
            return StatusCode::UNAUTHORIZED.into_response();
        }
        let saw = format!("probe={:?} host={:?}", seen("x-probe"), seen("host"));
        ws.on_upgrade(move |mut socket| async move {
            let _ = socket.send(ws::Message::Text(saw.into())).await;
            while socket.recv().await.is_some() {}
        })
    }

    async fn echo(mut socket: WebSocket) {
        while let Some(Ok(message)) = socket.recv().await {
            if matches!(message, ws::Message::Text(_) | ws::Message::Binary(_))
                && socket.send(message).await.is_err()
            {
                break;
            }
        }
    }

    async fn hello(mut socket: WebSocket) {
        let _ = socket.send(ws::Message::Ping("are you there".into())).await;
        let _ = socket.send(ws::Message::Binary("hello, client".into())).await;
        while let Some(Ok(message)) = socket.recv().await {
            if matches!(message, ws::Message::Close(_)) {
                CLOSED_CLEANLY.store(true, Ordering::SeqCst);
            }
        }
    }

    async fn close(mut socket: WebSocket) {
        let frame = ws::CloseFrame { code: 1013, reason: "try again later".into() };
        let _ = socket.send(ws::Message::Close(Some(frame))).await;
    }

    async fn silent(mut socket: WebSocket) {
        while socket.recv().await.is_some() {}
    }

    async fn serve() -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app()).await.unwrap() });
        addr
    }

    fn check(url: String, send: Option<&str>, expect: Option<&str>) -> WebSocketCheck {
        WebSocketCheck {
            url,
            headers: BTreeMap::new(),
            send: send.map(str::to_owned),
            expect: expect.map(str::to_owned),
            timeout: "2s".parse().unwrap(),
            tls: TlsPolicy::Verify,
        }
    }

    #[tokio::test]
    async fn a_completed_handshake_is_up() {
        let addr = serve().await;
        let outcome = run(&check(format!("ws://{addr}/silent"), None, None)).await;
        assert_eq!(outcome.verdict, Verdict::Up, "{outcome:?}");
        assert!(outcome.latency.is_some());
        assert_eq!(outcome.cert_expires_at, None);
    }

    #[tokio::test]
    async fn the_reply_must_contain_the_expected_text() {
        let addr = serve().await;
        let url = format!("ws://{addr}/echo");
        let ok = run(&check(url.clone(), Some("ping 42"), Some("42"))).await;
        assert_eq!(ok.verdict, Verdict::Up, "{ok:?}");
        let wrong = run(&check(url, Some("ping 42"), Some("pong"))).await;
        assert_eq!(reason(&wrong), "the reply `ping 42` does not contain `pong`");
    }

    #[tokio::test]
    async fn a_greeting_is_awaited_without_sending_and_pings_are_skipped() {
        let addr = serve().await;
        let outcome = run(&check(format!("ws://{addr}/hello"), None, Some("hello"))).await;
        assert_eq!(outcome.verdict, Verdict::Up, "{outcome:?}");
        let closed = time::timeout(Duration::from_secs(5), async {
            while !CLOSED_CLEANLY.load(Ordering::SeqCst) {
                tokio::task::yield_now().await;
            }
        });
        assert!(closed.await.is_ok(), "the check sent no close frame");
        let any = run(&check(format!("ws://{addr}/hello"), None, Some(""))).await;
        assert_eq!(any.verdict, Verdict::Up, "{any:?}");
    }

    #[tokio::test]
    async fn headers_go_with_the_upgrade_request() {
        let addr = serve().await;
        let url = format!("ws://{addr}/auth");
        let without = run(&check(url.clone(), None, None)).await;
        assert_eq!(
            reason(&without),
            "the server answered 401 Unauthorized instead of switching protocols"
        );

        let mut with = check(url, None, Some(""));
        with.headers.insert("Authorization".into(), "Bearer t0ken".into());
        with.headers.insert("X-Probe".into(), "hello".into());
        with.headers.insert("Host".into(), "virtual.example".into());
        with.expect = Some(r#"probe=Some("hello") host=Some("virtual.example")"#.into());
        let outcome = run(&with).await;
        assert_eq!(outcome.verdict, Verdict::Up, "{outcome:?}");
    }

    #[tokio::test]
    async fn an_invalid_header_is_down_without_its_value() {
        let addr = serve().await;
        let mut bad_name = check(format!("ws://{addr}/silent"), None, None);
        bad_name.headers.insert("bad header".into(), "x".into());
        assert!(reason(&run(&bad_name).await).starts_with("invalid header name \"bad header\""));

        let mut bad_value = check(format!("ws://{addr}/silent"), None, None);
        bad_value.headers.insert("Authorization".into(), "s3cret\nmore".into());
        let outcome = run(&bad_value).await;
        let reason = reason(&outcome);
        assert!(reason.starts_with("invalid value for header \"Authorization\""), "{reason}");
        assert!(!reason.contains("s3cret"), "{reason}");
    }

    #[tokio::test]
    async fn a_close_before_the_reply_is_down() {
        let addr = serve().await;
        let outcome = run(&check(format!("ws://{addr}/close"), Some("hi"), Some("x"))).await;
        assert_eq!(
            reason(&outcome),
            "the server closed the connection before replying (code 1013: try again later)"
        );
    }

    #[tokio::test]
    async fn a_page_that_does_not_upgrade_is_down() {
        let addr = serve().await;
        let outcome = run(&check(format!("ws://{addr}/plain"), None, None)).await;
        assert_eq!(reason(&outcome), "the server answered 200 OK instead of switching protocols");
        let outcome = run(&check(format!("ws://{addr}/missing"), None, None)).await;
        assert_eq!(
            reason(&outcome),
            "the server answered 404 Not Found instead of switching protocols"
        );
    }

    #[tokio::test]
    async fn a_silent_server_times_out_and_a_closed_port_is_down() {
        let addr = serve().await;
        let mut silent = check(format!("ws://{addr}/silent"), Some("hi"), Some("x"));
        silent.timeout = Interval::new(Duration::from_millis(300)).unwrap();
        assert_eq!(reason(&run(&silent).await), "timed out after 300ms");

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let closed = listener.local_addr().unwrap();
        drop(listener);
        let outcome = run(&check(format!("ws://{closed}/"), None, None)).await;
        let expected = format!("connecting to 127.0.0.1:{} failed", closed.port());
        assert!(reason(&outcome).starts_with(&expected), "{outcome:?}");
    }

    #[tokio::test]
    async fn a_url_password_stays_out_of_the_reason() {
        let addr = serve().await;
        let url = format!("ws://u:s3cret@{addr}/plain?password=s3cret");
        let outcome = run(&check(url, None, None)).await;
        assert!(!reason(&outcome).contains("s3cret"), "{outcome:?}");
    }

    #[test]
    fn urls_parse_into_targets() {
        let plain = target("ws://example.com/ws").unwrap();
        assert_eq!((plain.host.as_str(), plain.port, plain.tls), ("example.com", 80, false));
        let secure = target("wss://[::1]/ws").unwrap();
        assert_eq!((secure.host.as_str(), secure.port, secure.tls), ("::1", 443, true));
        assert_eq!(target("wss://h:8443").unwrap().port, 8443);
        assert_eq!(
            target("http://h/ws").err().as_deref(),
            Some("the scheme must be ws or wss, not http")
        );
        assert!(target("ws//h").is_err());
        let unicode = target("ws://bücher.example/ws").unwrap();
        assert_eq!(unicode.url.as_str(), "ws://xn--bcher-kva.example/ws");
        assert!(unicode.url.as_str().into_client_request().is_ok());
    }

    #[tokio::test]
    async fn an_invalid_url_is_down() {
        let outcome = run(&check("https://h/ws".to_owned(), None, None)).await;
        assert_eq!(
            reason(&outcome),
            "invalid WebSocket URL: the scheme must be ws or wss, not https"
        );
    }

    #[test]
    fn long_replies_are_cut_when_shown() {
        assert_eq!(shown("short"), "short");
        let cut = shown(&"é".repeat(MAX_SHOWN.saturating_add(5)));
        assert_eq!(cut.chars().count(), MAX_SHOWN.saturating_add(1));
        assert!(cut.ends_with('…'));
    }

    #[tokio::test]
    async fn wss_reports_the_certificate_and_follows_the_tls_policy() {
        let addr = serve_tls_app(app()).await;
        let mut insecure = check(format!("wss://{addr}/echo"), Some("over tls"), Some("tls"));
        insecure.tls = TlsPolicy::Insecure;
        let outcome = run(&insecure).await;
        assert_eq!(outcome.verdict, Verdict::Up, "{outcome:?}");
        let (year, month, day) = NOT_AFTER;
        let expected: Timestamp = format!("{year}-{month:02}-{day:02}T00:00:00Z").parse().unwrap();
        assert_eq!(outcome.cert_expires_at, Some(expected));

        insecure.expect = Some("not echoed".to_owned());
        let missed = run(&insecure).await;
        assert!(reason(&missed).starts_with("the reply"), "{missed:?}");
        assert_eq!(missed.cert_expires_at, Some(expected), "a failed exchange keeps the expiry");

        let verified = run(&check(format!("wss://{addr}/echo"), None, None)).await;
        let reason = reason(&verified);
        assert!(reason.starts_with("TLS handshake failed"), "{reason}");
    }
}
