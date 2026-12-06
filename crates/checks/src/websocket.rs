//! The WebSocket check: the upgrade handshake on a fresh connection then,
//! when the check asks for it, one text message sent and one reply read.
//!
//! TLS (`wss://`) is set up by [`crate::tls`], offering HTTP/1.1 in ALPN and
//! verifying with the platform verifier as the HTTP check's reqwest does, so
//! the server certificate's expiry is seen as the HTTP check sees it.
//! tungstenite only speaks the WebSocket protocol over the stream. The
//! check's headers are parsed as the HTTP check parses its own and added to
//! the upgrade request; their values never reach a down reason. Messages
//! are capped at [`MAX_BODY`]; the check's timeout covers everything from
//! the TCP connect to the reply.

use std::{fmt, time::Instant};

use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_tungstenite::{
    WebSocketStream, client_async_with_config,
    tungstenite::{
        self, Message,
        client::IntoClientRequest,
        http::StatusCode,
        protocol::{CloseFrame, WebSocketConfig},
    },
};
use url::Url;
use valycheck_core::{Outcome, WebSocketCheck};

use crate::{
    Certificate, down,
    endpoint::{ConnectError, Endpoint, Schemes},
    finish,
    http::{HeaderError, MAX_BODY, header_map},
    tls::Alpn,
};

/// The most characters of a reply a down reason quotes.
const MAX_SHOWN: usize = 100;

/// `ws://`, and `wss://` over TLS, on the HTTP ports.
const SCHEMES: Schemes = Schemes { plain: "ws", secure: "wss", port: 80, secure_port: 443 };

/// Why the check is down; its `Display` is the reason.
#[derive(Debug)]
enum Error {
    Connect(ConnectError),
    Request(Box<tungstenite::Error>),
    Header(HeaderError),
    /// The server answered the upgrade with this status instead.
    Rejected(StatusCode),
    Handshake(Box<tungstenite::Error>),
    Send(Box<tungstenite::Error>),
    Read(Box<tungstenite::Error>),
    /// The reply, which lacks the expected text.
    Mismatch {
        reply: String,
        expected: String,
    },
    /// The server closed the connection, with this close frame if any.
    Closed(Option<CloseFrame>),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Connect(err) => write!(f, "{err}"),
            Self::Request(err) => write!(f, "invalid upgrade request: {err}"),
            Self::Header(err) => write!(f, "{err}"),
            Self::Rejected(status) => {
                write!(f, "the server answered {status} instead of switching protocols")
            }
            Self::Handshake(err) => write!(f, "the WebSocket handshake failed: {err}"),
            Self::Send(err) => write!(f, "sending the message failed: {err}"),
            Self::Read(err) => write!(f, "reading the reply failed: {err}"),
            Self::Mismatch { reply, expected } => {
                write!(f, "the reply `{}` does not contain `{expected}`", shown(reply))
            }
            Self::Closed(frame) => closed(f, frame.as_ref()),
        }
    }
}

impl std::error::Error for Error {}

/// Connects to the check's URL, upgrades and, when asked, exchanges one
/// message.
pub(crate) async fn run(check: &WebSocketCheck) -> Outcome {
    let endpoint = match Endpoint::parse(check.url(), SCHEMES) {
        Ok(endpoint) => endpoint,
        Err(reason) => return down(format!("invalid WebSocket URL: {reason}")),
    };
    let start = Instant::now();
    let mut certificate = Certificate::default();
    let session = async {
        let (stream, expires_at) =
            endpoint.connect(check.tls, Alpn::Http1).await.map_err(Error::Connect)?;
        certificate.expires_at = expires_at;
        exchange(check, &endpoint.url, stream).await
    };
    let outcome = finish(check.timeout.as_duration(), start, session).await;
    certificate.reported_by(outcome)
}

/// The upgrade handshake on `stream`, then the message and the reply the
/// check asks for.
async fn exchange<S>(check: &WebSocketCheck, url: &Url, stream: S) -> Result<(), Error>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut request =
        url.as_str().into_client_request().map_err(|e| Error::Request(Box::new(e)))?;
    // Replaces a header the request already has (`Host`);
    // `WebSocketCheck::new` keeps the handshake's own out.
    request.headers_mut().extend(header_map(check.headers()).map_err(Error::Header)?);
    let config =
        WebSocketConfig::default().max_message_size(Some(MAX_BODY)).max_frame_size(Some(MAX_BODY));
    let (mut ws, _response) =
        client_async_with_config(request, stream, Some(config)).await.map_err(handshake_failed)?;
    if let Some(text) = &check.send {
        ws.send(Message::text(text.as_str())).await.map_err(|e| Error::Send(Box::new(e)))?;
    }
    if let Some(expected) = &check.expect {
        let reply = first_reply(&mut ws).await?;
        if !reply.contains(expected.as_str()) {
            return Err(Error::Mismatch { reply, expected: expected.clone() });
        }
    }
    // The check has passed: a server that drops the connection without
    // answering the close frame does not change that.
    let _ = ws.close(None).await;
    Ok(())
}

fn handshake_failed(err: tungstenite::Error) -> Error {
    match err {
        tungstenite::Error::Http(response) => Error::Rejected(response.status()),
        err => Error::Handshake(Box::new(err)),
    }
}

/// The first text or binary message (binary read as UTF-8, lossily);
/// pings and pongs are skipped.
async fn first_reply<S>(ws: &mut WebSocketStream<S>) -> Result<String, Error>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    while let Some(message) = ws.next().await {
        match message.map_err(|e| Error::Read(Box::new(e)))? {
            Message::Text(text) => return Ok(text.as_str().to_owned()),
            Message::Binary(data) => return Ok(String::from_utf8_lossy(&data).into_owned()),
            Message::Close(frame) => return Err(Error::Closed(frame)),
            Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => {}
        }
    }
    Err(Error::Closed(None))
}

/// Writes why the exchange ended with the server closing the connection.
fn closed(f: &mut fmt::Formatter<'_>, frame: Option<&CloseFrame>) -> fmt::Result {
    let reason = "the server closed the connection before replying";
    match frame {
        Some(frame) if frame.reason.is_empty() => write!(f, "{reason} (code {})", frame.code),
        Some(frame) => write!(f, "{reason} (code {}: {})", frame.code, shown(&frame.reason)),
        None => f.write_str(reason),
    }
}

/// `text` cut to [`MAX_SHOWN`] characters, marked with `…` when cut.
fn shown(text: &str) -> String {
    match text.char_indices().nth(MAX_SHOWN) {
        Some((end, _)) => format!("{}…", text.get(..end).unwrap_or(text)),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        net::SocketAddr,
        sync::atomic::{AtomicBool, Ordering},
        time::Duration,
    };

    use axum::{
        Router,
        extract::{
            Path,
            ws::{self, WebSocket, WebSocketUpgrade},
        },
        http::{HeaderMap, StatusCode},
        response::IntoResponse,
        routing::get,
    };
    use tokio::{net::TcpListener, time};
    use valycheck_core::{Interval, TlsPolicy, Verdict};

    use super::*;
    use crate::{http::tests::serve_tls_app, tests::reason, tls::tests::fixture_expiry};

    /// Set by the `/hello` route once a check's close frame arrived.
    static CLOSED_CLEANLY: AtomicBool = AtomicBool::new(false);

    /// `/echo` echoes data messages, `/hello` greets first, `/close` closes
    /// at once with a reason, `/drop` drops the connection without one,
    /// `/sized/{len}` greets with a text of `len` bytes, `/silent` never
    /// says anything, `/plain` is an ordinary page that does not upgrade
    /// and `/auth` upgrades only a request with `Authorization: Bearer
    /// t0ken`, then sends the `X-Probe` and `Host` it saw.
    fn app() -> Router {
        Router::new()
            .route("/auth", get(auth))
            .route("/drop", get(|ws: WebSocketUpgrade| async move { ws.on_upgrade(drop_socket) }))
            .route("/sized/{len}", get(sized))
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

    async fn drop_socket(socket: WebSocket) {
        drop(socket);
    }

    async fn sized(Path(len): Path<usize>, ws: WebSocketUpgrade) -> axum::response::Response {
        ws.on_upgrade(move |mut socket| async move {
            let _ = socket.send(ws::Message::Text("x".repeat(len).into())).await;
            while socket.recv().await.is_some() {}
        })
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
        with_headers(url, send, expect, &[])
    }

    fn with_headers(
        url: String,
        send: Option<&str>,
        expect: Option<&str>,
        headers: &[(&str, &str)],
    ) -> WebSocketCheck {
        let headers = headers.iter().map(|&(n, v)| (n.to_owned(), v.to_owned())).collect();
        let mut check = WebSocketCheck::new(url, headers).unwrap();
        check.send = send.map(str::to_owned);
        check.expect = expect.map(str::to_owned);
        check.timeout = "2s".parse().unwrap();
        check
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

        let headers =
            [("Authorization", "Bearer t0ken"), ("X-Probe", "hello"), ("Host", "virtual.example")];
        let mut with = with_headers(url, None, Some(""), &headers);
        with.expect = Some(r#"probe=Some("hello") host=Some("virtual.example")"#.into());
        let outcome = run(&with).await;
        assert_eq!(outcome.verdict, Verdict::Up, "{outcome:?}");
    }

    #[tokio::test]
    async fn an_invalid_header_is_down_without_its_value() {
        let addr = serve().await;
        let bad_name =
            with_headers(format!("ws://{addr}/silent"), None, None, &[("bad header", "x")]);
        assert!(reason(&run(&bad_name).await).starts_with("invalid header name \"bad header\""));

        let headers = [("Authorization", "s3cret\nmore")];
        let bad_value = with_headers(format!("ws://{addr}/silent"), None, None, &headers);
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
    async fn a_dropped_connection_is_down() {
        let addr = serve().await;
        let outcome = run(&check(format!("ws://{addr}/drop"), None, Some("x"))).await;
        let reason = reason(&outcome);
        assert!(reason.starts_with("reading the reply failed: "), "{reason}");
    }

    #[tokio::test]
    async fn a_message_over_the_size_limit_is_down() {
        let addr = serve().await;
        let at_limit = check(format!("ws://{addr}/sized/{MAX_BODY}"), None, Some("x"));
        let outcome = run(&at_limit).await;
        assert_eq!(outcome.verdict, Verdict::Up, "{outcome:?}");

        let over = MAX_BODY.saturating_add(1);
        let outcome = run(&check(format!("ws://{addr}/sized/{over}"), None, Some("x"))).await;
        let reason = reason(&outcome);
        assert!(reason.starts_with("reading the reply failed: "), "{reason}");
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

    fn target(url: &str) -> Result<Endpoint, crate::endpoint::UrlError> {
        Endpoint::parse(url, SCHEMES)
    }

    #[test]
    fn urls_parse_into_targets() {
        let plain = target("ws://example.com/ws").unwrap();
        assert_eq!((plain.host.as_str(), plain.port, plain.tls), ("example.com", 80, false));
        let secure = target("wss://[::1]/ws").unwrap();
        assert_eq!((secure.host.as_str(), secure.port, secure.tls), ("::1", 443, true));
        assert_eq!(target("wss://h:8443").unwrap().port, 8443);
        assert_eq!(
            target("http://h/ws").err().map(|e| e.to_string()).as_deref(),
            Some("the scheme must be ws or wss, not http")
        );
        assert!(target("ws//h").is_err());
        let unicode = target("ws://bücher.example/ws").unwrap();
        assert_eq!(unicode.url.as_str(), "ws://xn--bcher-kva.example/ws");
        assert!(unicode.url.as_str().into_client_request().is_ok());
    }

    #[tokio::test]
    async fn an_invalid_url_is_down() {
        // A wrong scheme cannot be built; a URL that only starts right can.
        let outcome = run(&check("ws://h:99999/ws".to_owned(), None, None)).await;
        assert_eq!(reason(&outcome), "invalid WebSocket URL: invalid port number");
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
        let expected = fixture_expiry();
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
