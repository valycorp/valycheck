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
use tokio::sync::{broadcast, watch};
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
pub use crate::status::{
    DuplicateSlug, InvalidSlug, InvalidStatusPage, Slug, StatusPage, StatusPageSet,
};

/// A whole value every request reads and only a reload replaces, such as a
/// config snapshot: the status pages and the receivers.
///
/// It is a `watch` channel holding the latest version. A request takes that
/// version without a lock, and replacing the value publishes the next one
/// whole; nobody waits for a change.
#[derive(Clone, Debug)]
struct Latest<T> {
    replaced_by: watch::Sender<T>,
    current: watch::Receiver<T>,
}

impl<T: Clone> Latest<T> {
    fn new(value: T) -> Self {
        let (replaced_by, current) = watch::channel(value);
        Self { replaced_by, current }
    }

    /// The current version.
    fn get(&self) -> T {
        self.current.borrow().clone()
    }

    /// Makes `value` the current version.
    fn set(&self, value: T) {
        drop(self.replaced_by.send_replace(value));
    }
}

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
    /// The monitor list's rows rendered for recent beats, shared by every
    /// subscriber of the live list ([`sse::LiveRows`]).
    live_rows: Arc<sse::LiveRows>,
    /// The public badges drawn recently, served for a short while
    /// ([`badge::BadgeCache`]).
    badges: Arc<badge::BadgeCache>,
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
    /// The public status pages from `valycheck.toml`, with their entries as
    /// last read, served for a short while. A reload replaces both together
    /// ([`AppState::set_status_pages`]).
    status_pages: Latest<status::StatusPages>,
    /// The bearer token the metrics endpoints require, besides API tokens
    /// with the `metrics` scope; open without either.
    metrics_token: Option<metrics::Token>,
    /// Sent after each change to the stored alerts, which the alerts page
    /// follows.
    alerts: broadcast::Sender<AlertChanged>,
    /// The receivers from `valycheck.toml`, as the receivers page shows
    /// them; a reload replaces them ([`AppState::set_receivers`]).
    receivers: Latest<Arc<[alerts::ReceiverInfo]>>,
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
            live_rows: Arc::default(),
            badges: Arc::default(),
            control: None,
            base_url: None,
            trusted_proxies: Arc::new([]),
            clock: Arc::new(auth::SystemClock),
            status_pages: Latest::new(status::StatusPages::default()),
            metrics_token: None,
            alerts: broadcast::channel(1).0,
            receivers: Latest::new(Arc::from([])),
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
    /// this there are none. Their slugs are unique: [`StatusPageSet`]
    /// holds no two pages on one.
    ///
    /// The pages are not fixed at start: [`AppState::set_status_pages`]
    /// replaces them later, as a reload does.
    #[must_use]
    pub fn with_status_pages(self, pages: StatusPageSet) -> Self {
        self.set_status_pages(pages);
        self
    }

    /// Replaces the status pages with `pages`, for every router built from
    /// this state and from any clone of it: a config reload calls it.
    ///
    /// Their entries as last read are dropped with the pages they belonged
    /// to, so a page whose matchers changed shows what it selects now, and
    /// not what it selected before, for as long as they are cached.
    pub fn set_status_pages(&self, pages: StatusPageSet) {
        let pages = pages.into_vec().into();
        self.status_pages.set(status::StatusPages { pages, cache: Arc::default() });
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
    ///
    /// The list is not fixed at start: [`AppState::set_receivers`] replaces
    /// it later, as a reload does.
    #[must_use]
    pub fn with_receivers(self, receivers: &BTreeMap<String, Receiver>) -> Self {
        self.set_receivers(receivers);
        self
    }

    /// Replaces the receivers the receivers page lists with `receivers`, for
    /// every router built from this state and from any clone of it: a config
    /// reload calls it. A receiver left out loses its card and its test
    /// sends at once.
    pub fn set_receivers(&self, receivers: &BTreeMap<String, Receiver>) {
        self.receivers.set(alerts::ReceiverInfo::all(receivers).into());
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
    use std::cell::RefCell;
    use std::io;
    use std::sync::{Arc, Mutex, Once};

    use tempfile::TempDir;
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
            check: Check::Tcp(TcpCheck { host: "127.0.0.1".parse().unwrap(), port: 1 }),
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

    thread_local! {
        /// Where the log lines emitted on this thread go, while a test captures them.
        static CAPTURE: RefCell<Option<Logs>> = const { RefCell::new(None) };
    }

    /// The writer of the global test subscriber: the calling thread's capture,
    /// or nowhere when its test is not capturing.
    struct ThreadLogs;

    impl io::Write for ThreadLogs {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            CAPTURE.with_borrow_mut(|capture| match capture {
                Some(logs) => logs.write(bytes),
                None => Ok(bytes.len()),
            })
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// Stops capturing this thread's log lines when dropped.
    pub struct CaptureGuard;

    impl Drop for CaptureGuard {
        fn drop(&mut self) {
            CAPTURE.set(None);
        }
    }

    /// Captures every event at `DEBUG` and above logged on this thread
    /// (a `#[tokio::test]` runs its requests on it) while the guard lives.
    ///
    /// A scoped `tracing::subscriber::set_default` is not enough: while it is the
    /// only dispatcher, tracing caches each callsite's interest as computed on
    /// whichever thread registers the callsite first, so another test thread
    /// reaching the same log line leaves it disabled for this one. One global
    /// subscriber gives every thread the same interest; its writer hands each line
    /// to the emitting thread's capture.
    pub fn capture_logs() -> (CaptureGuard, Logs) {
        static GLOBAL: Once = Once::new();
        GLOBAL.call_once(|| {
            let subscriber = tracing_subscriber::fmt()
                .with_max_level(tracing::Level::DEBUG)
                .with_ansi(false)
                .with_writer(|| ThreadLogs)
                .finish();
            tracing::subscriber::set_global_default(subscriber)
                .expect("no other test in this crate sets a global subscriber");
        });
        // A callsite registered while the global subscriber was being set may have
        // cached a stale `never`; recompute every interest against it.
        tracing::callsite::rebuild_interest_cache();
        let logs = Logs::default();
        CAPTURE.set(Some(logs.clone()));
        (CaptureGuard, logs)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::net::SocketAddr;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode, header};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};
    use tokio_util::sync::CancellationToken;
    use tower::ServiceExt;

    use super::test_support::{capture_logs, monitor, state};
    use super::{Receiver, StatusPage, StatusPageSet, TestFuture, TestSender, router, serve};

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

    /// A test sender that records which receivers it was asked about.
    #[derive(Debug, Default)]
    struct Asked(Mutex<Vec<String>>);

    impl TestSender for Asked {
        fn send_test<'a>(&'a self, receiver: &'a str) -> TestFuture<'a> {
            self.0.lock().unwrap().push(receiver.to_owned());
            Box::pin(async { Ok(()) })
        }
    }

    /// A config with one webhook receiver called `name`.
    fn receiver(name: &str) -> BTreeMap<String, Receiver> {
        #[derive(serde::Deserialize)]
        struct File {
            receiver: Vec<valycheck_notify::NamedReceiver>,
        }
        let host = name.replace(' ', "-");
        let file: File = toml::from_str(&format!(
            "[[receiver]]\nname = \"{name}\"\nwebhook = {{ url = \"https://{host}.example.com/hook\" }}"
        ))
        .unwrap();
        valycheck_notify::Alerting::new(file.receiver, Vec::new()).unwrap().receivers().clone()
    }

    async fn get_with(app: axum::Router, uri: &str, cookie: Option<&str>) -> (StatusCode, String) {
        let mut request = Request::get(uri);
        if let Some(cookie) = cookie {
            request = request.header(header::COOKIE, cookie);
        }
        let response = app.oneshot(request.body(Body::empty()).unwrap()).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, String::from_utf8(body.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn status_pages_and_receivers_are_replaced_under_a_built_router() {
        let (state, _dir) = state().await;
        let store = state.store.clone();
        store.insert_monitor(&monitor("public-api")).await.unwrap();
        let mut staging = monitor("staging-db").into_parts();
        staging.labels = valycheck_core::Labels::from([("env".to_owned(), "staging".to_owned())]);
        store.insert_monitor(&valycheck_core::Monitor::new(staging).unwrap()).await.unwrap();
        let page = |toml: &str| toml::from_str::<StatusPage>(toml).unwrap();
        let old = page("slug = \"old\"\ntitle = \"Old\"");
        let asked = Arc::new(Asked::default());
        let state = state
            .with_status_pages(StatusPageSet::new(vec![old]).unwrap())
            .with_receivers(&receiver("oncall mail"))
            .with_test_sender(asked.clone());
        let cookie = super::auth::admin_cookie(&store).await;
        let app = router(state.clone());

        let (status, html) = get_with(app.clone(), "/status/old", None).await;
        assert_eq!(status, StatusCode::OK, "{html}");
        assert!(html.contains("public-api") && html.contains("staging-db"), "{html}");
        let (status, html) = get_with(app.clone(), "/receivers", Some(&cookie)).await;
        assert_eq!(status, StatusCode::OK, "{html}");
        assert!(html.contains("<h2>oncall mail</h2>"), "{html}");

        // The reload: one page leaves and another is added; one receiver
        // leaves and another is added, after the router was built.
        let added = page(
            r#"slug = "added"
title = "Added"
matchers = ["env = staging"]"#,
        );
        state.set_status_pages(StatusPageSet::new(vec![added]).unwrap());
        state.set_receivers(&receiver("hook"));
        let (status, html) = get_with(app.clone(), "/status/old", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{html}");
        assert!(!html.contains("logout") && !html.contains("public-api"), "a public 404: {html}");
        let (status, html) = get_with(app.clone(), "/status/added", None).await;
        assert_eq!(status, StatusCode::OK, "{html}");
        assert!(html.contains("<h1>Added</h1>"), "{html}");
        assert!(html.contains("staging-db") && !html.contains("public-api"), "{html}");

        let (status, html) = get_with(app.clone(), "/receivers", Some(&cookie)).await;
        assert_eq!(status, StatusCode::OK, "{html}");
        assert!(html.contains("<h2>hook</h2>") && !html.contains("oncall mail"), "{html}");
        let request = Request::post("/receivers/test")
            .header(header::COOKIE, cookie.as_str())
            .header("HX-Request", "true")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from("receiver=oncall+mail"))
            .unwrap();
        let response = app.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "the receiver is gone");
        assert!(asked.0.lock().unwrap().is_empty(), "no test reached a removed receiver");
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
