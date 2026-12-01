//! The HTTP check: one request whose response must meet every assertion.
//!
//! The client follows up to [`MAX_REDIRECTS`] redirects that stay on the
//! check's host (see [`redirect_policy`]), keeps no idle connections (each run opens a fresh one, so the TLS handshake and its
//! certificate are seen every time) and reads at most [`MAX_BODY`] bytes of
//! the body. The check's timeout covers the whole exchange, body included.

use std::{
    collections::BTreeMap,
    error::Error as _,
    fmt,
    sync::LazyLock,
    time::{Duration, Instant},
};

use jiff::Timestamp;
use reqwest::{
    Client, Response, Url,
    header::{HeaderMap, HeaderName, HeaderValue, InvalidHeaderName, InvalidHeaderValue},
    redirect,
    tls::TlsInfo,
};
use valycheck_core::{
    Assertion, HttpCheck, HttpResponse, Method, Outcome, TlsPolicy, Verdict, first_failure,
};

use crate::{down, not_after};

/// The most body bytes read; the rest is left unread, and assertions see
/// only this much.
pub(crate) const MAX_BODY: usize = 1024 * 1024;

/// The most redirects followed before the request fails.
pub(crate) const MAX_REDIRECTS: usize = 10;

/// What a check with no assertions asserts: a 2xx status.
static DEFAULT_ASSERTIONS: LazyLock<Vec<Assertion>> =
    LazyLock::new(|| "2xx".parse().map(Assertion::Status).into_iter().collect());

/// One client per TLS policy, built on first use and shared by every check.
static VERIFYING: LazyLock<reqwest::Result<Client>> = LazyLock::new(|| client(TlsPolicy::Verify));
static INSECURE: LazyLock<reqwest::Result<Client>> = LazyLock::new(|| client(TlsPolicy::Insecure));

/// A header the check cannot send; its `Display` names the header but never
/// quotes its value.
#[derive(Debug)]
pub(crate) enum HeaderError {
    Name { name: String, source: InvalidHeaderName },
    Value { name: String, source: InvalidHeaderValue },
}

impl fmt::Display for HeaderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Name { name, source } => write!(f, "invalid header name {name:?}: {source}"),
            Self::Value { name, source } => {
                write!(f, "invalid value for header {name:?}: {source}")
            }
        }
    }
}

impl std::error::Error for HeaderError {}

/// A redirect chain longer than [`MAX_REDIRECTS`].
#[derive(Debug)]
struct TooManyRedirects;

impl fmt::Display for TooManyRedirects {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "more than {MAX_REDIRECTS} redirects")
    }
}

impl std::error::Error for TooManyRedirects {}

/// Why the request got no response; its `Display` is the reason the check is
/// down.
#[derive(Debug)]
enum Error {
    Header(HeaderError),
    TimedOut {
        method: reqwest::Method,
        timeout: Duration,
    },
    /// The request failed; the error holds no URL, which may hold a password.
    Failed {
        method: reqwest::Method,
        source: reqwest::Error,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Header(err) => write!(f, "{err}"),
            Self::TimedOut { method, timeout } => {
                write!(f, "{method} request timed out after {timeout:?}")
            }
            Self::Failed { method, source } => {
                write!(f, "{method} request failed: {}", describe(source))
            }
        }
    }
}

impl std::error::Error for Error {}

/// Sends the check's request and judges the response.
pub(crate) async fn run(check: &HttpCheck) -> Outcome {
    let client = match shared(check.tls) {
        Ok(client) => client,
        Err(err) => return down(format!("cannot set up the HTTP client: {}", describe(err))),
    };
    match fetch(client, check).await {
        Ok(response) => judge(&check.assertions, &response, Timestamp::now()),
        Err(err) => down(err.to_string()),
    }
}

fn shared(tls: TlsPolicy) -> Result<&'static Client, &'static reqwest::Error> {
    let client = match tls {
        TlsPolicy::Verify => &*VERIFYING,
        TlsPolicy::Insecure => &*INSECURE,
    };
    client.as_ref()
}

fn client(tls: TlsPolicy) -> reqwest::Result<Client> {
    // reqwest is built without a bundled crypto provider and uses the process
    // default. The error only says one is installed already, which is kept.
    let _ = rustls::crypto::ring::default_provider().install_default();
    Client::builder()
        .tls_info(true)
        .tls_danger_accept_invalid_certs(tls == TlsPolicy::Insecure)
        .redirect(redirect_policy())
        .pool_max_idle_per_host(0)
        .build()
}

/// Which redirects the check follows: up to [`MAX_REDIRECTS`] of them, each
/// to the host the check's URL names and never from `https` to `http`.
///
/// The monitored server, not the admin, chooses where a redirect points. A
/// hop to another host would let it steer the check, and the check's own
/// headers (reqwest strips only the standard credential headers on such a
/// hop), to any address the deployment can reach, such as a cloud metadata
/// endpoint. Such a redirect is not followed: its 3xx response is what the
/// assertions judge, so the check is down unless it asserts a 3xx status.
/// To monitor the target, point the check at it.
fn redirect_policy() -> redirect::Policy {
    redirect::Policy::custom(|attempt| {
        // The first URL is the check's own, not a redirect.
        if attempt.previous().len() > MAX_REDIRECTS {
            return attempt.error(TooManyRedirects);
        }
        match attempt.previous().first() {
            Some(from) if stays_on_host(from, attempt.url()) => attempt.follow(),
            _ => attempt.stop(),
        }
    })
}

/// Whether a redirect from `from` to `to` keeps to `from`'s host (on any
/// port) without leaving `https`.
fn stays_on_host(from: &Url, to: &Url) -> bool {
    from.host() == to.host() && (from.scheme() != "https" || to.scheme() == "https")
}

/// The outcome of `response`: up when it meets every assertion (a 2xx status
/// when there are none), measuring certificate expiry from `now`.
fn judge(assertions: &[Assertion], response: &HttpResponse, now: Timestamp) -> Outcome {
    let assertions = if assertions.is_empty() { &DEFAULT_ASSERTIONS } else { assertions };
    let verdict = match first_failure(assertions, response, now) {
        None => Verdict::Up,
        Some(failure) => Verdict::Down { reason: failure.reason },
    };
    Outcome { verdict, latency: Some(response.elapsed), cert_expires_at: response.cert_expires_at }
}

/// Sends the request and reads the response.
async fn fetch(client: &Client, check: &HttpCheck) -> Result<HttpResponse, Error> {
    let method = method(check.method);
    let timeout = check.timeout.as_duration();
    let failed = |err: reqwest::Error| {
        let method = method.clone();
        if err.is_timeout() {
            Error::TimedOut { method, timeout }
        } else {
            Error::Failed { method, source: err.without_url() }
        }
    };
    let request = client
        .request(method.clone(), &check.url)
        .headers(header_map(&check.headers).map_err(Error::Header)?)
        .timeout(timeout);
    let start = Instant::now();
    let mut response = request.send().await.map_err(failed)?;
    let status = response.status().as_u16();
    let cert_expires_at = response
        .extensions()
        .get::<TlsInfo>()
        .and_then(TlsInfo::peer_certificate)
        .and_then(not_after);
    let body = read_capped(&mut response).await.map_err(failed)?;
    Ok(HttpResponse { status, body, elapsed: start.elapsed(), cert_expires_at })
}

fn method(method: Method) -> reqwest::Method {
    match method {
        Method::Get => reqwest::Method::GET,
        Method::Head => reqwest::Method::HEAD,
        Method::Post => reqwest::Method::POST,
        Method::Put => reqwest::Method::PUT,
        Method::Patch => reqwest::Method::PATCH,
        Method::Delete => reqwest::Method::DELETE,
        Method::Options => reqwest::Method::OPTIONS,
    }
}

/// `headers` as a header map; the first invalid name or value is the
/// error, which names the header but never quotes its value. The WebSocket
/// check sends its headers through this too.
pub(crate) fn header_map(headers: &BTreeMap<String, String>) -> Result<HeaderMap, HeaderError> {
    headers
        .iter()
        .map(|(name, value)| {
            let header = HeaderName::try_from(name.as_str())
                .map_err(|source| HeaderError::Name { name: name.clone(), source })?;
            let value = HeaderValue::try_from(value.as_str())
                .map_err(|source| HeaderError::Value { name: name.clone(), source })?;
            Ok((header, value))
        })
        .collect()
}

/// The body, up to [`MAX_BODY`] bytes.
async fn read_capped(response: &mut Response) -> reqwest::Result<Vec<u8>> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        let room = MAX_BODY.saturating_sub(body.len());
        body.extend(chunk.iter().take(room));
        if body.len() >= MAX_BODY {
            break;
        }
    }
    Ok(body)
}

/// `err` and its sources, outermost first: reqwest's own message rarely
/// says what went wrong. A request's error is stripped of its URL before it
/// gets here.
fn describe(err: &reqwest::Error) -> String {
    let mut text = err.to_string();
    let mut source = err.source();
    while let Some(err) = source {
        text.push_str(": ");
        text.push_str(&err.to_string());
        source = err.source();
    }
    text
}

#[cfg(test)]
pub(crate) mod tests {
    use std::{
        collections::BTreeMap,
        io,
        net::SocketAddr,
        sync::{Arc, Mutex},
        time::Duration,
    };

    use axum::{
        Router,
        http::{HeaderMap as Headers, Method as Verb, StatusCode, header::CONTENT_TYPE},
        response::Redirect,
        routing::{any, get},
    };
    use rustls::{ServerConfig, pki_types::PrivatePkcs8KeyDer};
    use tokio::net::{TcpListener, TcpStream};
    use tokio_rustls::{TlsAcceptor, server::TlsStream};
    use valycheck_core::{Cmp, Interval, StatusRange};

    use super::*;
    use crate::tests::reason;

    fn app() -> Router {
        Router::new()
            .route("/ok", get(|| async { "all ok" }))
            .route("/fail", get(|| async { (StatusCode::SERVICE_UNAVAILABLE, "down") }))
            .route("/hang", get(std::future::pending::<&str>))
            .route(
                "/json",
                get(|| async {
                    ([(CONTENT_TYPE, "application/json")], r#"{"status":"ok","count":3}"#)
                }),
            )
            .route("/big", get(|| async { vec![b'x'; MAX_BODY + 10] }))
            .route("/redirect", get(|| async { Redirect::to("/ok") }))
            .route("/redirect-echo", get(|| async { Redirect::to("/echo") }))
            .route("/loop", get(|| async { Redirect::to("/loop") }))
            .route(
                "/echo",
                any(|verb: Verb, headers: Headers| async move {
                    let probe = headers.get("x-probe").and_then(|v| v.to_str().ok()).unwrap_or("");
                    format!("{verb} {probe}")
                }),
            )
    }

    /// Serves [`app`] over plain HTTP on a free local port.
    async fn serve() -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app()).await.unwrap() });
        addr
    }

    fn check(url: String, assertions: Vec<Assertion>) -> HttpCheck {
        HttpCheck {
            url,
            method: Method::Get,
            headers: BTreeMap::new(),
            timeout: Interval::new(Duration::from_secs(5)).unwrap(),
            tls: TlsPolicy::Verify,
            assertions,
        }
    }

    async fn get_path(path: &str, assertions: Vec<Assertion>) -> Outcome {
        let addr = serve().await;
        run(&check(format!("http://{addr}{path}"), assertions)).await
    }

    fn status(range: &str) -> Assertion {
        Assertion::Status(range.parse::<StatusRange>().unwrap())
    }

    fn json(pointer: &str, op: Cmp, value: serde_json::Value) -> Assertion {
        Assertion::JsonPointer { pointer: pointer.parse().unwrap(), op, value }
    }

    #[tokio::test]
    async fn ok_response_is_up() {
        let outcome = get_path("/ok", Vec::new()).await;
        assert_eq!(outcome.verdict, Verdict::Up);
        assert!(outcome.latency.is_some());
        assert_eq!(outcome.cert_expires_at, None);
    }

    #[tokio::test]
    async fn server_error_is_down_by_default() {
        let outcome = get_path("/fail", Vec::new()).await;
        assert_eq!(reason(&outcome), "status 503 not in 2xx");
        assert!(outcome.latency.is_some(), "a response that arrived has a latency");
    }

    #[tokio::test]
    async fn a_status_assertion_replaces_the_default() {
        let outcome = get_path("/fail", vec![status("5xx")]).await;
        assert_eq!(outcome.verdict, Verdict::Up);
    }

    #[tokio::test]
    async fn slow_response_times_out() {
        let addr = serve().await;
        let mut check = check(format!("http://{addr}/hang"), Vec::new());
        check.timeout = Interval::new(Duration::from_millis(300)).unwrap();
        let outcome = run(&check).await;
        assert_eq!(reason(&outcome), "GET request timed out after 300ms");
    }

    #[tokio::test]
    async fn refused_connection_is_down() {
        let addr = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap();
        let outcome = run(&check(format!("http://{addr}/"), Vec::new())).await;
        let reason = reason(&outcome);
        assert!(reason.starts_with("GET request failed: "), "{reason}");
        assert!(!reason.contains(&addr.to_string()), "the URL is left out: {reason}");
    }

    #[tokio::test]
    async fn body_assertions() {
        let up = get_path("/ok", vec![status("200"), Assertion::BodyContains("all ok".into())]);
        assert_eq!(up.await.verdict, Verdict::Up);
        let down = get_path("/ok", vec![Assertion::BodyNotContains("ok".into())]).await;
        assert_eq!(reason(&down), r#"body contains "ok""#);
    }

    #[tokio::test]
    async fn json_assertions() {
        let up = get_path(
            "/json",
            vec![json("/status", Cmp::Eq, "ok".into()), json("/count", Cmp::Lt, 5.into())],
        );
        assert_eq!(up.await.verdict, Verdict::Up);
        let down = get_path("/json", vec![json("/count", Cmp::Gt, 5.into())]).await;
        assert_eq!(reason(&down), "/count is 3, expected > 5");
    }

    #[tokio::test]
    async fn sends_method_and_headers() {
        let addr = serve().await;
        let mut check = check(
            format!("http://{addr}/echo"),
            vec![Assertion::BodyContains("POST hello".into())],
        );
        check.method = Method::Post;
        check.headers.insert("X-Probe".into(), "hello".into());
        assert_eq!(run(&check).await.verdict, Verdict::Up);
    }

    #[tokio::test]
    async fn invalid_header_is_down() {
        let mut check = check("http://127.0.0.1:1/".into(), Vec::new());
        check.headers.insert("bad header".into(), "x".into());
        assert!(reason(&run(&check).await).starts_with("invalid header name"));
    }

    #[tokio::test]
    async fn follows_redirects() {
        let outcome = get_path("/redirect", vec![Assertion::BodyContains("all ok".into())]).await;
        assert_eq!(outcome.verdict, Verdict::Up);
    }

    #[tokio::test]
    async fn a_redirect_on_the_same_host_keeps_the_headers() {
        let addr = serve().await;
        let mut check = check(
            format!("http://{addr}/redirect-echo"),
            vec![Assertion::BodyContains("GET hello".into())],
        );
        check.headers.insert("X-Probe".into(), "hello".into());
        assert_eq!(run(&check).await.verdict, Verdict::Up);
    }

    #[tokio::test]
    async fn a_redirect_loop_is_down() {
        let outcome = get_path("/loop", Vec::new()).await;
        let reason = reason(&outcome);
        assert!(reason.contains("more than 10 redirects"), "{reason}");
    }

    /// Serves, on 127.0.0.1, an app that records the headers of every request.
    async fn serve_recorder() -> (SocketAddr, Arc<Mutex<Vec<Headers>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let record = Arc::clone(&seen);
        let app = Router::new().route(
            "/{*path}",
            any(move |headers: Headers| async move {
                record.lock().unwrap().push(headers);
                "elsewhere"
            }),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (addr, seen)
    }

    /// A monitored server whose redirect points at another host (`localhost`
    /// rather than `127.0.0.1`) gets its 3xx response judged; the other host
    /// sees no request, so none of the check's headers reach it.
    #[tokio::test]
    async fn a_redirect_to_another_host_is_not_followed() {
        let (elsewhere, seen) = serve_recorder().await;
        let target = format!("http://localhost:{}/steal", elsewhere.port());
        let app = Router::new().route("/away", get(move || async move { Redirect::to(&target) }));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let mut away = check(format!("http://{addr}/away"), Vec::new());
        away.headers.insert("X-Api-Key".into(), "s3cret".into());
        away.headers.insert("Authorization".into(), "Bearer s3cret".into());
        assert_eq!(reason(&run(&away).await), "status 303 not in 2xx");
        away.assertions = vec![status("3xx")];
        assert_eq!(run(&away).await.verdict, Verdict::Up);
        assert!(seen.lock().unwrap().is_empty(), "the other host was asked");

        // The recorder does answer when asked directly.
        let direct = run(&check(format!("http://{elsewhere}/x"), Vec::new())).await;
        assert_eq!(direct.verdict, Verdict::Up);
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn redirects_stay_on_the_host_and_on_https() {
        let url = |text: &str| Url::parse(text).unwrap();
        let from = url("http://example.com/a");
        assert!(stays_on_host(&from, &url("http://example.com/b")));
        assert!(stays_on_host(&from, &url("https://EXAMPLE.com:8443/b")), "upgrade, any port");
        assert!(!stays_on_host(&from, &url("http://www.example.com/")));
        assert!(!stays_on_host(&from, &url("http://169.254.169.254/latest/meta-data/")));
        assert!(!stays_on_host(&url("https://example.com/"), &url("http://example.com/")));
        assert!(!stays_on_host(&url("http://127.0.0.1/"), &url("http://localhost/")));
    }

    #[tokio::test]
    async fn body_read_is_capped() {
        let addr = serve().await;
        let check = check(format!("http://{addr}/big"), Vec::new());
        let response = fetch(shared(TlsPolicy::Verify).unwrap(), &check).await.unwrap();
        assert_eq!(response.body.len(), MAX_BODY);
    }

    /// A TLS listener for `axum::serve`: accepts TCP connections and completes
    /// the handshake, skipping connections whose handshake fails.
    pub(crate) struct TlsListener {
        tcp: TcpListener,
        acceptor: TlsAcceptor,
    }

    impl axum::serve::Listener for TlsListener {
        type Io = TlsStream<TcpStream>;
        type Addr = SocketAddr;

        async fn accept(&mut self) -> (Self::Io, Self::Addr) {
            loop {
                let Ok((tcp, addr)) = self.tcp.accept().await else { continue };
                if let Ok(tls) = self.acceptor.accept(tcp).await {
                    return (tls, addr);
                }
            }
        }

        fn local_addr(&self) -> io::Result<Self::Addr> {
            self.tcp.local_addr()
        }
    }

    /// When the fixture's self-signed certificate expires.
    pub(crate) const NOT_AFTER: (i32, u8, u8) = (2100, 1, 2);

    /// Serves [`app`] over HTTPS with a self-signed certificate for 127.0.0.1
    /// that expires on [`NOT_AFTER`].
    async fn serve_tls() -> SocketAddr {
        serve_tls_app(app()).await
    }

    /// Serves `app` over HTTPS with a self-signed certificate for 127.0.0.1
    /// that expires on [`NOT_AFTER`].
    pub(crate) async fn serve_tls_app(app: Router) -> SocketAddr {
        let mut params = rcgen::CertificateParams::new(vec!["127.0.0.1".to_owned()]).unwrap();
        let (year, month, day) = NOT_AFTER;
        params.not_after = rcgen::date_time_ymd(year, month, day);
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
        let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = tcp.local_addr().unwrap();
        let listener = TlsListener { tcp, acceptor: TlsAcceptor::from(Arc::new(config)) };
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        addr
    }

    fn tls_check(addr: SocketAddr, tls: TlsPolicy, assertions: Vec<Assertion>) -> HttpCheck {
        HttpCheck { tls, ..check(format!("https://{addr}/ok"), assertions) }
    }

    #[tokio::test]
    async fn insecure_policy_accepts_self_signed_and_captures_expiry() {
        let addr = serve_tls().await;
        let check =
            tls_check(addr, TlsPolicy::Insecure, vec![Assertion::CertExpiresAfter { days: 1 }]);
        let outcome = run(&check).await;
        assert_eq!(outcome.verdict, Verdict::Up, "{outcome:?}");
        let expected: Timestamp = "2100-01-02T00:00:00Z".parse().unwrap();
        assert_eq!(outcome.cert_expires_at, Some(expected));
    }

    #[tokio::test]
    async fn expiry_assertion_sees_the_certificate() {
        let addr = serve_tls().await;
        let days = 40_000;
        let outcome =
            run(&tls_check(addr, TlsPolicy::Insecure, vec![Assertion::CertExpiresAfter { days }]))
                .await;
        let reason = reason(&outcome);
        assert!(reason.contains("less than 40000 days away"), "{reason}");
        assert!(outcome.cert_expires_at.is_some(), "a failed assertion keeps the expiry");
    }

    #[tokio::test]
    async fn verify_policy_rejects_self_signed() {
        let addr = serve_tls().await;
        let outcome = run(&tls_check(addr, TlsPolicy::Verify, Vec::new())).await;
        let reason = reason(&outcome);
        assert!(reason.contains("certificate"), "{reason}");
        assert_eq!(outcome.cert_expires_at, None);
    }
}
