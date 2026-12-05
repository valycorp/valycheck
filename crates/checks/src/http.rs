//! The HTTP check: one request whose response must meet every assertion.
//!
//! The check follows up to [`MAX_REDIRECTS`] redirects itself, by default
//! only those that stay on the check's host (see [`next_hop`]). The client
//! keeps no idle connections (each run opens a fresh one, so the TLS handshake
//! and its certificate are seen every time) and reads at most [`MAX_BODY`]
//! bytes of the body. The check's timeout covers the whole exchange, every
//! redirect and the body included.

use std::{
    collections::BTreeMap,
    error::Error as _,
    fmt,
    sync::LazyLock,
    time::{Duration, Instant},
};

use jiff::Timestamp;
use reqwest::{
    Client, Response, StatusCode, Url,
    header::{HeaderMap, HeaderName, HeaderValue, InvalidHeaderName, InvalidHeaderValue, LOCATION},
    redirect,
    tls::TlsInfo,
};
use valycheck_core::{
    Assertion, FollowRedirects, HttpCheck, HttpResponse, Method, Outcome, TlsPolicy, Verdict,
    first_failure,
};

use crate::{down, tls::not_after};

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
    /// The redirect chain was longer than [`MAX_REDIRECTS`].
    TooManyRedirects {
        method: reqwest::Method,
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
            Self::TooManyRedirects { method } => {
                write!(f, "{method} request failed: more than {MAX_REDIRECTS} redirects")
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
        // The check follows redirects itself, in `fetch`.
        .redirect(redirect::Policy::none())
        .pool_max_idle_per_host(0)
        .build()
}

/// Whether to follow a redirect to `to`, and with the check's own headers.
///
/// The monitored server, not the admin, chooses where a redirect points. A
/// hop to another host would let it steer the check, and the check's own
/// headers, to any address the deployment can reach, such as a cloud
/// metadata endpoint. So by default ([`FollowRedirects::SameHost`]) only a
/// redirect to the host of the check's URL (on any port) is followed; any
/// other is not, and its 3xx response is what the assertions judge, so the
/// check is down unless it asserts a 3xx status. With
/// [`FollowRedirects::AnyHost`] the admin accepts that steering: a redirect
/// elsewhere is followed too, but without the check's headers, which go only
/// to the URL's host. Neither ever follows a redirect from `https` to `http`.
fn next_hop(follow: FollowRedirects, check_url: &Url, from: &Url, to: &Url) -> Option<HopHeaders> {
    if from.scheme() == "https" && to.scheme() != "https" {
        return None;
    }
    match (to.host() == check_url.host(), follow) {
        (true, _) => Some(HopHeaders::Kept),
        (false, FollowRedirects::AnyHost) => Some(HopHeaders::Dropped),
        (false, FollowRedirects::SameHost) => None,
    }
}

/// Whether a request carries the check's own headers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HopHeaders {
    Kept,
    Dropped,
}

/// Where `response` redirects to, resolved against its URL; `None` for a
/// response that is not a redirect or has no usable `Location`.
fn redirect_target(response: &Response) -> Option<Url> {
    let status = response.status();
    if !matches!(
        status,
        StatusCode::MOVED_PERMANENTLY
            | StatusCode::FOUND
            | StatusCode::SEE_OTHER
            | StatusCode::TEMPORARY_REDIRECT
            | StatusCode::PERMANENT_REDIRECT
    ) {
        return None;
    }
    let location = response.headers().get(LOCATION)?.to_str().ok()?;
    response.url().join(location).ok()
}

/// The method of the request that follows a `status` redirect of a
/// `method` request: a 301, 302 or 303 turns anything but `HEAD` into
/// `GET`, as browsers and reqwest do; a 307 or 308 keeps it.
fn redirected_method(status: StatusCode, method: &reqwest::Method) -> reqwest::Method {
    let keeps = matches!(status, StatusCode::TEMPORARY_REDIRECT | StatusCode::PERMANENT_REDIRECT);
    if keeps || method == reqwest::Method::HEAD { method.clone() } else { reqwest::Method::GET }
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
    let start = Instant::now();
    let left = || timeout.saturating_sub(start.elapsed());
    let mut response = follow(client, check, &method, left, failed).await?;
    let status = response.status().as_u16();
    let cert_expires_at = response
        .extensions()
        .get::<TlsInfo>()
        .and_then(TlsInfo::peer_certificate)
        .and_then(not_after);
    let body = read_capped(&mut response).await.map_err(failed)?;
    Ok(HttpResponse { status, body, elapsed: start.elapsed(), cert_expires_at })
}

/// Sends the check's `method` request with its headers and follows the
/// redirects [`next_hop`] allows, each request given the time `left`.
/// Returns the first response not followed.
async fn follow(
    client: &Client,
    check: &HttpCheck,
    method: &reqwest::Method,
    left: impl Fn() -> Duration,
    failed: impl Fn(reqwest::Error) -> Error + Copy,
) -> Result<Response, Error> {
    let headers = header_map(&check.headers).map_err(Error::Header)?;
    let request = client.request(method.clone(), &check.url).headers(headers.clone());
    let mut response = request.timeout(left()).send().await.map_err(failed)?;
    // The URL the check names, as reqwest parsed it for the first request.
    let check_url = response.url().clone();
    let mut sent = HopHeaders::Kept;
    let mut hop_method = method.clone();
    let mut redirects = 0;
    while let Some(to) = redirect_target(&response) {
        let Some(hop) = next_hop(check.follow_redirects, &check_url, response.url(), &to) else {
            break;
        };
        if redirects == MAX_REDIRECTS {
            return Err(Error::TooManyRedirects { method: method.clone() });
        }
        redirects = redirects.saturating_add(1);
        // Once a hop has left the URL's host, the headers stay behind.
        if hop == HopHeaders::Dropped {
            sent = HopHeaders::Dropped;
        }
        hop_method = redirected_method(response.status(), &hop_method);
        let request = client.request(hop_method.clone(), to).timeout(left());
        let request =
            if sent == HopHeaders::Kept { request.headers(headers.clone()) } else { request };
        response = request.send().await.map_err(failed)?;
    }
    Ok(response)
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
            .route("/redirect-echo", any(|| async { Redirect::to("/echo") }))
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
            follow_redirects: FollowRedirects::SameHost,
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
    async fn a_redirected_post_is_followed_as_a_get() {
        let addr = serve().await;
        let mut check = check(
            format!("http://{addr}/redirect-echo"),
            vec![Assertion::BodyContains("GET hello".into())],
        );
        check.method = Method::Post;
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

    /// With `follow_redirects = "any_host"` a redirect to another host is
    /// followed, and that host gets none of the check's headers.
    #[tokio::test]
    async fn any_host_follows_a_redirect_elsewhere_without_the_headers() {
        let (elsewhere, seen) = serve_recorder().await;
        let target = format!("http://localhost:{}/landed", elsewhere.port());
        let app = Router::new().route("/away", get(move || async move { Redirect::to(&target) }));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let mut away =
            check(format!("http://{addr}/away"), vec![Assertion::BodyContains("elsewhere".into())]);
        away.follow_redirects = FollowRedirects::AnyHost;
        away.headers.insert("X-Api-Key".into(), "s3cret".into());
        away.headers.insert("Authorization".into(), "Bearer s3cret".into());
        let outcome = run(&away).await;
        assert_eq!(outcome.verdict, Verdict::Up, "{outcome:?}");
        let seen = seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 1);
        assert!(
            !seen[0].contains_key("x-api-key") && !seen[0].contains_key("authorization"),
            "{seen:?}"
        );
    }

    #[test]
    fn redirects_stay_on_the_host_and_on_https() {
        let url = |text: &str| Url::parse(text).unwrap();
        let hop = |from: &Url, to: &str| next_hop(FollowRedirects::SameHost, from, from, &url(to));
        let from = url("http://example.com/a");
        assert_eq!(hop(&from, "http://example.com/b"), Some(HopHeaders::Kept));
        let upgrade = hop(&from, "https://EXAMPLE.com:8443/b");
        assert_eq!(upgrade, Some(HopHeaders::Kept), "upgrade, any port");
        assert_eq!(hop(&from, "http://www.example.com/"), None);
        assert_eq!(hop(&from, "http://169.254.169.254/latest/meta-data/"), None);
        assert_eq!(hop(&url("https://example.com/"), "http://example.com/"), None);
        assert_eq!(hop(&url("http://127.0.0.1/"), "http://localhost/"), None);
    }

    #[test]
    fn any_host_follows_elsewhere_without_the_headers_and_never_to_http() {
        let url = |text: &str| Url::parse(text).unwrap();
        let check_url = url("http://example.com/");
        let hop = |from: &str, to: &str| {
            next_hop(FollowRedirects::AnyHost, &check_url, &url(from), &url(to))
        };
        let away = hop("http://example.com/", "https://www.example.com/");
        assert_eq!(away, Some(HopHeaders::Dropped));
        let back = hop("https://www.example.com/", "https://example.com/b");
        assert_eq!(back, Some(HopHeaders::Kept));
        assert_eq!(hop("https://www.example.com/", "http://other.example/"), None, "downgrade");
    }

    #[test]
    fn a_see_other_turns_the_method_into_get() {
        use reqwest::Method as M;
        assert_eq!(redirected_method(StatusCode::SEE_OTHER, &M::POST), M::GET);
        assert_eq!(redirected_method(StatusCode::FOUND, &M::HEAD), M::HEAD);
        assert_eq!(redirected_method(StatusCode::TEMPORARY_REDIRECT, &M::POST), M::POST);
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
