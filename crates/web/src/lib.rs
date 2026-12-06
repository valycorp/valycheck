//! HTTP server: routes, server-rendered views, SSE, auth and metrics.
//!
//! [`router`] builds the axum [`Router`] over an [`AppState`]; [`serve`] runs it on
//! a bound listener until a [`CancellationToken`] is cancelled. Every route but
//! a few public ones needs the admin's session.
//!
//! The public surface is the items at this root and nothing else: every
//! module, the views included, is private, and the binary reaches the web
//! only through these re-exports.
#![forbid(unsafe_code)]

mod alerts;
mod api;
mod assets;
mod auth;
mod badge;
mod base_url;
mod control;
mod detail;
mod list;
mod maintenance;
mod manage;
mod metrics;
mod push;
mod sse;
mod status;
mod tokens;
mod views;

use std::collections::BTreeMap;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::Router;
use axum::extract::{MatchedPath, Request};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware;
use axum::response::Response;
use axum::routing::get;
use tokio::net::TcpListener;
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;
use tower_http::trace::TraceLayer;
use valycheck_core::Event;
use valycheck_notify::Receiver;
use valycheck_store::Store;

pub use crate::alerts::{AlertChanged, TestFuture, TestSender};
pub use crate::auth::{AuthConfig, InvalidCredentials, check_credentials, hash_password};
pub use crate::base_url::{BaseUrl, InvalidBaseUrl};
pub use crate::control::{ControlError, ControlFuture, MonitorControl, SchedulerStopped};
pub use crate::maintenance::{MaintenanceControl, MaintenanceFuture};
pub use crate::metrics::Metrics;
pub use crate::push::{PushSink, UnknownToken};
pub use crate::status::{InvalidSlug, InvalidStatusPage, Slug, StatusPage};

/// What every handler can reach.
///
/// Each part the scheduler provides is one field with a `with_*` builder. It
/// is cloned per request, so each field is a cheap handle (a pool, a sender,
/// an `Arc`).
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct AppState {
    store: Store,
    auth: AuthConfig,
    limiter: Arc<auth::Limiter>,
    metrics: Metrics,
    push: Arc<dyn PushSink>,
    /// The scheduler's event broadcast, which the live views subscribe to.
    events: broadcast::Sender<Event>,
    /// Told about every monitor the web adds, changes or deletes; without
    /// one, changes reach the scheduler when it next starts.
    control: Option<Arc<dyn MonitorControl>>,
    /// The public URL valycheck is reached at (`VALYCHECK_BASE_URL`),
    /// for push URLs and the CSRF origin check.
    base_url: Option<BaseUrl>,
    /// The reverse proxies whose `X-Forwarded-For` names the client that
    /// login rate limiting counts against; none by default.
    trusted_proxies: Arc<[IpAddr]>,
    /// The wall clock the second factor reads: its pending-login expiry and
    /// TOTP steps.
    clock: Arc<dyn auth::Clock>,
    /// The public status pages, from `valycheck.toml`.
    status_pages: Arc<[StatusPage]>,
    /// The status pages' entries as last read, served for a short while.
    status_cache: Arc<status::EntriesCache>,
    /// The bearer token the metrics endpoints require, besides API tokens
    /// with the `metrics` scope; open without either.
    metrics_token: Option<metrics::Token>,
    /// Sent after each change to the stored alerts, which the alerts page
    /// follows.
    alerts: broadcast::Sender<AlertChanged>,
    /// The receivers from `valycheck.toml`, as the receivers page shows them.
    receivers: Arc<[alerts::ReceiverInfo]>,
    /// Sends the receivers page's test notifications; without one the
    /// button says tests are not available.
    test_sender: Option<Arc<dyn TestSender>>,
    /// The binary's maintenance windows; without one the page lists only
    /// the stored windows, which apply when valycheck next starts.
    maintenance: Option<Arc<dyn MaintenanceControl>>,
    /// Cancelled when [`serve`] stops: the live streams end with it, as the
    /// server waits for every open response before it returns.
    shutdown: CancellationToken,
}

impl AppState {
    /// The state over `store`, with sessions set up by `auth`.
    #[must_use]
    pub fn new(store: Store, auth: AuthConfig) -> Self {
        let (events, _) = broadcast::channel(1);
        Self {
            store,
            auth,
            limiter: Arc::default(),
            metrics: Metrics::default(),
            push: Arc::new(push::NoPushes),
            events,
            control: None,
            base_url: None,
            trusted_proxies: Arc::new([]),
            clock: Arc::new(auth::SystemClock),
            status_pages: Arc::new([]),
            status_cache: Arc::default(),
            metrics_token: None,
            alerts: broadcast::channel(1).0,
            receivers: Arc::new([]),
            test_sender: None,
            maintenance: None,
            shutdown: CancellationToken::new(),
        }
    }

    /// The same state recording into `metrics`, shared with the scheduler,
    /// instead of metrics of its own.
    #[must_use]
    pub fn with_metrics(mut self, metrics: Metrics) -> Self {
        self.metrics = metrics;
        self
    }

    /// Sends push reports to `sink`; without one every push token is unknown.
    #[must_use]
    pub fn with_push(mut self, sink: Arc<dyn PushSink>) -> Self {
        self.push = sink;
        self
    }

    /// Live views follow `events`, the scheduler's event broadcast. Until
    /// this is set they get a broadcast nobody publishes to.
    #[must_use]
    pub fn with_events(mut self, events: broadcast::Sender<Event>) -> Self {
        self.events = events;
        self
    }

    /// Tells `control` about monitor changes made in the web UI.
    #[must_use]
    pub fn with_monitor_control(mut self, control: Arc<dyn MonitorControl>) -> Self {
        self.control = Some(control);
        self
    }

    /// The public URL valycheck is reached at, such as
    /// `https://status.example.com`; push URLs are shown under it, and form
    /// posts from its origin pass the CSRF check behind a proxy.
    #[must_use]
    pub fn with_base_url(mut self, base_url: BaseUrl) -> Self {
        self.base_url = Some(base_url);
        self
    }

    /// Trusts `proxies` to name the client in `X-Forwarded-For`: a request
    /// from one of them counts against the forwarded address in login rate
    /// limiting, instead of the proxy's own. Without this every request
    /// counts against its peer address, which behind a proxy is the proxy.
    #[must_use]
    pub fn with_trusted_proxies(mut self, proxies: Vec<IpAddr>) -> Self {
        self.trusted_proxies = proxies.into_iter().map(|ip| ip.to_canonical()).collect();
        self
    }

    /// Serves `pages` under `/status/<slug>`, open to anyone; without
    /// this there are none. Slugs are expected to be unique (the config
    /// checks); a repeated slug serves its first page.
    #[must_use]
    pub fn with_status_pages(mut self, pages: Vec<StatusPage>) -> Self {
        self.status_pages = pages.into();
        self.status_cache = Arc::default();
        self
    }

    /// `/metrics` and `/metrics/monitors` answer only requests carrying
    /// `Authorization: Bearer <token>`, with this token or an API token
    /// holding the `metrics` scope.
    #[must_use]
    pub fn with_metrics_token(mut self, token: &str) -> Self {
        self.metrics_token = Some(metrics::Token::new(token));
        self
    }

    /// The alerts page follows `alerts`, sent to after each change to the
    /// stored alerts. Until this is set it gets a broadcast nobody sends to.
    #[must_use]
    pub fn with_alert_events(mut self, alerts: broadcast::Sender<AlertChanged>) -> Self {
        self.alerts = alerts;
        self
    }

    /// Lists `receivers` (from `valycheck.toml`) on the receivers page,
    /// read-only; without this there are none.
    #[must_use]
    pub fn with_receivers(mut self, receivers: &BTreeMap<String, Receiver>) -> Self {
        self.receivers = alerts::ReceiverInfo::all(receivers).into();
        self
    }

    /// Sends the receivers page's test notifications through `sender`.
    #[must_use]
    pub fn with_test_sender(mut self, sender: Arc<dyn TestSender>) -> Self {
        self.test_sender = Some(sender);
        self
    }

    /// Lists the windows from `valycheck.toml` on the maintenance page and
    /// applies the windows added or deleted there through `control`.
    #[must_use]
    pub fn with_maintenance(mut self, control: Arc<dyn MaintenanceControl>) -> Self {
        self.maintenance = Some(control);
        self
    }
}

/// The `Content-Security-Policy` of every response that sets none itself.
/// Pages load scripts, styles and images from valycheck only (the images
/// include the ones Basecoat's stylesheet carries inline, as `data:`), connect
/// only back to it (the live views' event streams) and are never framed, the
/// public status pages included, so there is no per-route exception to keep
/// correct.
const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; img-src 'self' data:; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

/// Builds the application router: every route, behind the CSRF check and the
/// admin guard, with sessions, security headers and request tracing.
///
/// Embedded assets are under `/assets/`; any unknown path gets the HTML
/// `404` page (after login, so the guard gives nothing away), except under
/// `/api/`, which answers JSON after the token check.
pub fn router(state: AppState) -> Router {
    let sessions = auth::session_layer(&state.store, state.auth);
    let tracked = state.metrics.clone();
    Router::new()
        .route("/healthz", get(healthz))
        .route("/assets/{*path}", get(assets::serve))
        .merge(auth::routes())
        .merge(metrics::routes())
        .merge(list::routes())
        .merge(push::routes())
        .merge(manage::routes())
        .merge(status::routes())
        .merge(badge::routes())
        .merge(detail::routes())
        .merge(alerts::routes())
        .merge(maintenance::routes())
        .merge(tokens::routes())
        .merge(api::routes())
        .fallback(views::not_found)
        .layer(middleware::from_fn_with_state(state.clone(), auth::require_admin))
        .layer(middleware::from_fn_with_state(state.clone(), auth::csrf))
        .layer(sessions)
        .layer(middleware::map_response(security_headers))
        .layer(TraceLayer::new_for_http().make_span_with(request_span))
        .layer(middleware::from_fn_with_state(tracked, metrics::track))
        .with_state(state)
}

/// Adds the content security policy, `nosniff` and a referrer policy to
/// `response`, keeping any a handler set itself (the badge's stricter one).
async fn security_headers(mut response: Response) -> Response {
    let headers = response.headers_mut();
    for (name, value) in [
        (header::CONTENT_SECURITY_POLICY, CONTENT_SECURITY_POLICY),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        // Push URLs, with their tokens, are shown on pages.
        (header::REFERRER_POLICY, "same-origin"),
    ] {
        headers.entry(name).or_insert(HeaderValue::from_static(value));
    }
    response
}

/// The trace span of `request`: its method and matched route, never the
/// path itself, which for `/push/{token}` is the credential.
fn request_span(request: &Request) -> tracing::Span {
    let route =
        request.extensions().get::<MatchedPath>().map_or("<unmatched>", MatchedPath::as_str);
    tracing::debug_span!("request", method = %request.method(), route)
}

/// Serves [`router`] on `listener` until `shutdown` is cancelled.
///
/// On cancellation the server stops accepting connections, ends the live
/// event streams and returns once the in-flight requests have finished. Each
/// request carries its peer address, which login rate limiting keys on (or
/// on the forwarded address, for a peer set with
/// [`AppState::with_trusted_proxies`]).
///
/// # Errors
///
/// Returns the I/O error that stopped the server, if any.
pub async fn serve(
    listener: TcpListener,
    state: AppState,
    shutdown: CancellationToken,
) -> io::Result<()> {
    let state = AppState { shutdown: shutdown.clone(), ..state };
    let app = router(state).into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, app).with_graceful_shutdown(shutdown.cancelled_owned()).await
}

/// Liveness probe: the process is up and serving HTTP.
async fn healthz() -> (StatusCode, &'static str) {
    (StatusCode::OK, "ok")
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::io;
    use std::sync::{Arc, Mutex};

    use tempfile::TempDir;
    use tracing::subscriber::DefaultGuard;
    use tracing_subscriber::fmt::MakeWriter;
    use valycheck_core::{Check, Labels, Monitor, MonitorId, Source, TcpCheck};
    use valycheck_store::Store;

    use super::{AppState, AuthConfig};

    /// A UI monitor named `name` that checks a local TCP port.
    pub fn monitor(name: &str) -> Monitor {
        Monitor::new(valycheck_core::MonitorParts {
            id: MonitorId::new(name),
            name: name.to_owned(),
            interval: "30s".parse().unwrap(),
            retries: 0,
            labels: Labels::new(),
            source: Source::Ui,
            badges: false,
            check: Check::Tcp(TcpCheck { host: "127.0.0.1".to_owned(), port: 1 }),
        })
        .unwrap()
    }

    /// State over a fresh database in a temporary directory, removed when the
    /// returned guard drops.
    pub async fn state() -> (AppState, TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("valycheck.db")).await.unwrap();
        (AppState::new(store, AuthConfig::default()), dir)
    }

    /// What was logged on this thread, as formatted lines.
    #[derive(Clone, Debug, Default)]
    pub struct Logs(Arc<Mutex<Vec<u8>>>);

    impl Logs {
        pub fn text(&self) -> String {
            String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
        }
    }

    impl io::Write for Logs {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl MakeWriter<'_> for Logs {
        type Writer = Self;

        fn make_writer(&self) -> Self::Writer {
            self.clone()
        }
    }

    /// Captures every event at `DEBUG` and above logged on this thread
    /// (a `#[tokio::test]` runs its requests on it) while the guard lives.
    pub fn capture_logs() -> (DefaultGuard, Logs) {
        let logs = Logs::default();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::DEBUG)
            .with_ansi(false)
            .with_writer(logs.clone())
            .finish();
        (tracing::subscriber::set_default(subscriber), logs)
    }
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;
    use std::time::Duration;

    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode, header};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};
    use tokio_util::sync::CancellationToken;
    use tower::ServiceExt;

    use super::test_support::{capture_logs, state};
    use super::{router, serve};

    async fn get(uri: &str) -> (StatusCode, String) {
        let (state, _dir) = state().await;
        let request = Request::get(uri).body(Body::empty()).unwrap();
        let response = router(state).oneshot(request).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 1024).await.unwrap();
        (status, String::from_utf8(body.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn debug_keeps_the_metrics_token_out() {
        let (state, _dir) = state().await;
        let state = state.with_metrics_token("s3cret");
        let debug = format!("{state:?}");
        assert!(debug.contains("metrics_token"), "{debug}");
        assert!(!debug.contains("s3cret"), "{debug}");
    }

    #[tokio::test]
    async fn healthz_is_ok() {
        assert_eq!(get("/healthz").await, (StatusCode::OK, "ok".to_owned()));
    }

    #[tokio::test]
    async fn unknown_route_needs_login() {
        assert_eq!(get("/nope").await.0, StatusCode::SEE_OTHER);
    }

    #[tokio::test]
    async fn the_request_span_names_the_route_not_the_push_token() {
        let (state, _dir) = state().await;
        let (_guard, logs) = capture_logs();
        let request = Request::get("/push/s3cr3t-push-token").body(Body::empty()).unwrap();
        router(state).oneshot(request).await.unwrap();
        let logs = logs.text();
        assert!(logs.contains(r#"route="/push/{token}""#), "{logs}");
        assert!(!logs.contains("s3cr3t-push-token"), "{logs}");
    }

    #[tokio::test]
    async fn pages_and_error_pages_carry_the_security_headers() {
        let (state, _dir) = state().await;
        let app = router(state);
        // No admin yet: the setup page. A post from nowhere: the CSRF error page.
        let page = Request::get("/setup").body(Body::empty()).unwrap();
        let error = Request::post("/logout").body(Body::empty()).unwrap();
        for (request, status) in [(page, StatusCode::OK), (error, StatusCode::FORBIDDEN)] {
            let response = app.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), status);
            let headers = response.headers();
            let csp = headers.get(header::CONTENT_SECURITY_POLICY).unwrap().to_str().unwrap();
            for directive in
                ["default-src 'self'", "img-src 'self' data:", "frame-ancestors 'none'"]
            {
                assert!(csp.contains(directive), "{status}: {csp}");
            }
            assert_eq!(headers.get(header::X_CONTENT_TYPE_OPTIONS).unwrap(), "nosniff");
            assert_eq!(headers.get(header::REFERRER_POLICY).unwrap(), "same-origin");
        }
    }

    async fn http_get(addr: SocketAddr, path: &str) -> String {
        let mut stream = TcpStream::connect(addr).await.unwrap();
        let request = format!("GET {path} HTTP/1.1\r\nHost: test\r\nConnection: close\r\n\r\n");
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).await.unwrap();
        response
    }

    #[tokio::test]
    async fn serve_exits_when_token_is_cancelled() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let token = CancellationToken::new();
        let (state, _dir) = state().await;
        let server = tokio::spawn(serve(listener, state, token.clone()));

        let response = http_get(addr, "/healthz").await;
        assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");

        token.cancel();
        // An upper bound only: the server returns as soon as it sees the token.
        let result = tokio::time::timeout(Duration::from_secs(5), server)
            .await
            .expect("server did not stop after cancellation");
        result.unwrap().unwrap();
        assert!(TcpStream::connect(addr).await.is_err(), "listener still open");
    }
}
