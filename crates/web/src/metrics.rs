//! Prometheus metrics, on two endpoints with different meanings.
//!
//! - `/metrics` is about valycheck itself: how long checks take by kind,
//!   how late the scheduler starts them, store query latency, HTTP requests,
//!   notification send results, and scheduler events alerting fell behind
//!   on and missed. [`Metrics`] holds these; the scheduler,
//!   the store's callers, the HTTP layer ([`track`]) and later the notifier
//!   feed it.
//! - `/metrics/monitors` is about what is monitored. It is built at scrape
//!   time from the store, one series set per monitor labelled `monitor` (its
//!   name), `kind` and the monitor's own labels, sanitized with
//!   [`label_name`]:
//!   - `valycheck_monitor_up`: 1 when the latest check passed, 0 when it
//!     failed; absent before the first check.
//!   - `valycheck_monitor_health{state}`: 1 for the current health (`up`,
//!     `pending`, `down`, `maintenance`, `paused`), 0 for the others. A
//!     monitor with no stored health yet is up, as the scheduler starts it.
//!   - `valycheck_monitor_response_seconds`: the latest check's latency.
//!   - `valycheck_monitor_cert_expiry_timestamp_seconds`: when the TLS
//!     certificate the latest check saw expires.
//!   - `valycheck_monitor_last_check_timestamp_seconds`: when the latest
//!     check ran.
//!
//! Both are in the Prometheus text format (0.0.4). Both are public (see the
//! auth module) until the state carries a metrics token or an API token with
//! the `metrics` scope exists: then each answers `401` to a request without
//! `Authorization: Bearer <token>` naming either, and `403` to an API token
//! without that scope.

use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::{MatchedPath, Request, State};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use prometheus_client::collector::Collector;
use prometheus_client::encoding::prometheus_text::{CONTENT_TYPE, encode};
use prometheus_client::encoding::{DescriptorEncoder, EncodeLabelSet, EncodeMetric};
use prometheus_client::metrics::MetricType;
use prometheus_client::metrics::counter::Counter;
use prometheus_client::metrics::family::Family;
use prometheus_client::metrics::gauge::ConstGauge;
use prometheus_client::metrics::histogram::{Histogram, exponential_buckets};
use prometheus_client::registry::Registry;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use valycheck_core::{Beat, Check, Health, Monitor, RESERVED_LABELS, Verdict, label_name};
use valycheck_store::{Scope, Store};

use crate::api::{HEALTHS, health_name};
use crate::tokens::{self, Denied};
use crate::{AppState, list};

/// A family of histograms built by a plain function.
type Histograms<L> = Family<L, Histogram, fn() -> Histogram>;

/// valycheck's own metrics, served on `/metrics`.
///
/// Each instance has its own registry (there is no global one) and is cheap
/// to clone: clones share the registry, so the scheduler and the web server
/// hold the same metrics.
#[derive(Clone)]
pub struct Metrics {
    inner: Arc<Inner>,
}

struct Inner {
    registry: Registry,
    check_duration: Histograms<KindLabels>,
    scheduler_lag: Histogram,
    store_duration: Histograms<QueryLabels>,
    http_requests: Family<RequestLabels, Counter>,
    http_duration: Histograms<RouteLabels>,
    notifications: Family<NotificationLabels, Counter>,
    missed_events: Counter,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq, EncodeLabelSet)]
struct KindLabels {
    kind: &'static str,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq, EncodeLabelSet)]
struct QueryLabels {
    query: &'static str,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq, EncodeLabelSet)]
struct RequestLabels {
    method: &'static str,
    route: String,
    status: u16,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq, EncodeLabelSet)]
struct RouteLabels {
    method: &'static str,
    route: String,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq, EncodeLabelSet)]
struct NotificationLabels {
    receiver: String,
    result: &'static str,
}

/// Check durations: 5 ms to about 41 s.
fn check_buckets() -> Histogram {
    Histogram::new(exponential_buckets(0.005, 2.0, 14))
}

/// Scheduler lag: 1 ms to about 2 s.
fn lag_buckets() -> Histogram {
    Histogram::new(exponential_buckets(0.001, 2.0, 12))
}

/// Store queries: 0.5 ms to about 1 s.
fn query_buckets() -> Histogram {
    Histogram::new(exponential_buckets(0.0005, 2.0, 12))
}

/// HTTP requests: 1 ms to about 4 s.
fn request_buckets() -> Histogram {
    Histogram::new(exponential_buckets(0.001, 2.0, 13))
}

impl Default for Metrics {
    fn default() -> Self {
        let mut registry = Registry::with_prefix("valycheck");
        let check_duration = Histograms::new_with_constructor(check_buckets);
        registry.register(
            "check_duration_seconds",
            "How long each check took to run, by check kind",
            check_duration.clone(),
        );
        let scheduler_lag = lag_buckets();
        registry.register(
            "scheduler_lag_seconds",
            "How late checks started after their scheduled tick",
            scheduler_lag.clone(),
        );
        let store_duration = Histograms::new_with_constructor(query_buckets);
        registry.register(
            "store_query_duration_seconds",
            "How long store queries took, by query",
            store_duration.clone(),
        );
        let http_requests = Family::default();
        registry.register(
            "http_requests",
            "HTTP requests served, by method, route and status",
            http_requests.clone(),
        );
        let http_duration = Histograms::new_with_constructor(request_buckets);
        registry.register(
            "http_request_duration_seconds",
            "How long HTTP requests took until their response started, by method and route",
            http_duration.clone(),
        );
        let notifications = Family::default();
        registry.register(
            "notifications",
            "Notifications sent, by receiver and result (success or failure)",
            notifications.clone(),
        );
        let missed_events = register_missed_events(&mut registry);
        let inner = Inner {
            registry,
            check_duration,
            scheduler_lag,
            store_duration,
            http_requests,
            http_duration,
            notifications,
            missed_events,
        };
        Self { inner: Arc::new(inner) }
    }
}

/// Registers the count of scheduler events alerting missed.
fn register_missed_events(registry: &mut Registry) -> Counter {
    let missed_events = Counter::default();
    registry.register(
        "alerting_missed_events",
        "Scheduler events alerting fell behind on and missed, each gap followed by a resync from the store",
        missed_events.clone(),
    );
    missed_events
}

impl fmt::Debug for Metrics {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Metrics").finish_non_exhaustive()
    }
}

impl Metrics {
    /// Records that a run of `check` took `took`.
    pub fn observe_check(&self, check: &Check, took: Duration) {
        let labels = KindLabels { kind: check.kind() };
        self.inner.check_duration.get_or_create(&labels).observe(took.as_secs_f64());
    }

    /// Records that a check started `lag` after its scheduled tick.
    pub fn observe_scheduler_lag(&self, lag: Duration) {
        self.inner.scheduler_lag.observe(lag.as_secs_f64());
    }

    /// Records that the store query named `query` (such as `"append_beat"`)
    /// took `took`.
    pub fn observe_store_query(&self, query: &'static str, took: Duration) {
        let labels = QueryLabels { query };
        self.inner.store_duration.get_or_create(&labels).observe(took.as_secs_f64());
    }

    /// Records a notification sent to `receiver`, successfully or not.
    pub fn record_notification(&self, receiver: &str, sent: bool) {
        let result = if sent { "success" } else { "failure" };
        let labels = NotificationLabels { receiver: receiver.to_owned(), result };
        self.inner.notifications.get_or_create(&labels).inc();
    }

    /// Records that alerting fell `missed` scheduler events behind and
    /// lost them.
    pub fn record_missed_events(&self, missed: u64) {
        self.inner.missed_events.inc_by(missed);
    }

    /// Records an HTTP request to `route` (the matched route pattern, never
    /// the raw path, so the series stay few) answered with `status`.
    fn observe_request(&self, method: &Method, route: &str, status: StatusCode, took: Duration) {
        let method = method_label(method);
        let requests = RequestLabels { method, route: route.to_owned(), status: status.as_u16() };
        self.inner.http_requests.get_or_create(&requests).inc();
        let route = RouteLabels { method, route: route.to_owned() };
        self.inner.http_duration.get_or_create(&route).observe(took.as_secs_f64());
    }

    /// Every metric, in the Prometheus text format.
    ///
    /// # Errors
    ///
    /// When a metric fails to encode.
    pub fn encode(&self) -> Result<String, fmt::Error> {
        let mut out = String::new();
        encode(&mut out, &self.inner.registry)?;
        Ok(out)
    }
}

/// A method as a label: the standard ones by name, anything else as
/// `other`, so a client cannot mint series.
fn method_label(method: &Method) -> &'static str {
    match *method {
        Method::GET => "GET",
        Method::HEAD => "HEAD",
        Method::POST => "POST",
        Method::PUT => "PUT",
        Method::PATCH => "PATCH",
        Method::DELETE => "DELETE",
        Method::OPTIONS => "OPTIONS",
        _ => "other",
    }
}

/// The two metrics routes.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/metrics", get(own)).route("/metrics/monitors", get(monitors))
}

/// Counts every request and times it until its response starts, by method,
/// matched route and status. A request no route matched counts under the
/// route `unmatched`.
pub(crate) async fn track(
    State(metrics): State<Metrics>,
    request: Request,
    next: Next,
) -> Response {
    let started = Instant::now();
    let method = request.method().clone();
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map_or_else(|| "unmatched".to_owned(), |path| path.as_str().to_owned());
    let response = next.run(request).await;
    metrics.observe_request(&method, &route, response.status(), started.elapsed());
    response
}

/// `GET /metrics`: valycheck's own metrics.
async fn own(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(refused) = refuse(&state, &headers).await {
        return refused;
    }
    exposition(state.metrics.encode())
}

/// `GET /metrics/monitors`: one series set per monitor, from the store.
async fn monitors(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(refused) = refuse(&state, &headers).await {
        return refused;
    }
    let started = Instant::now();
    let statuses = load(&state.store).await;
    state.metrics.observe_store_query("metrics_monitors", started.elapsed());
    match statuses {
        Ok(statuses) => exposition(render_monitors(statuses)),
        Err(e) => {
            tracing::error!(error = %e, "cannot read the monitors for a scrape");
            (StatusCode::INTERNAL_SERVER_ERROR, "cannot read the monitors\n").into_response()
        }
    }
}

/// The bearer token the metrics endpoints take (`--metrics-token`). Its
/// `Debug` never shows it; [`Token::expose`] is the one way to read it.
#[derive(Clone)]
pub(crate) struct Token(Arc<str>);

impl Token {
    pub(crate) fn new(token: &str) -> Self {
        Self(token.into())
    }

    /// The token itself, to compare a request's against.
    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token([redacted])")
    }
}

/// `None` to serve a metrics request, or the response refusing it.
///
/// The endpoints are guarded once the state has a metrics token or any API
/// token holds the `metrics` scope; then a request needs
/// `Authorization: Bearer` with either. Without both they are open, and a
/// token sent anyway is not checked.
async fn refuse(state: &AppState, headers: &HeaderMap) -> Option<Response> {
    let given = tokens::bearer(headers);
    if let (Some(expected), Some(given)) = (state.metrics_token.as_ref().map(Token::expose), given)
        && same_token(expected, given)
    {
        return None;
    }
    let Err(denied) = tokens::authorize(&state.store, given, Scope::Metrics).await else {
        return None;
    };
    // With a metrics token configured the endpoints are guarded whatever the
    // store holds, so a store failure here cannot turn a 401 into a 500.
    let guarded = state.metrics_token.is_some()
        || match state.store.any_token_allows(Scope::Metrics).await {
            Ok(any) => any,
            Err(e) => return Some(unavailable(&e)),
        };
    if !guarded {
        return None;
    }
    Some(match denied {
        Denied::Unauthenticated => {
            let challenge = [(header::WWW_AUTHENTICATE, "Bearer realm=\"valycheck\"")];
            (StatusCode::UNAUTHORIZED, challenge, "a bearer token is required\n").into_response()
        }
        Denied::Forbidden => {
            let challenge = [(
                header::WWW_AUTHENTICATE,
                "Bearer realm=\"valycheck\", error=\"insufficient_scope\", scope=\"metrics\"",
            )];
            (StatusCode::FORBIDDEN, challenge, "the token lacks the metrics scope\n")
                .into_response()
        }
        Denied::Store(e) => unavailable(&e),
    })
}

/// A `500` for a store failure while checking a token; the cause is logged.
fn unavailable(e: &valycheck_store::Error) -> Response {
    tracing::error!(error = %e, "cannot check a metrics token");
    (StatusCode::INTERNAL_SERVER_ERROR, "cannot check the token\n").into_response()
}

/// Whether `given` is `expected`, in a time that depends neither on where
/// they first differ nor on their lengths: their SHA-256 digests are
/// compared in constant time.
fn same_token(expected: &str, given: &str) -> bool {
    let (expected, given) = (Sha256::digest(expected), Sha256::digest(given));
    expected.as_slice().ct_eq(given.as_slice()).into()
}

fn exposition(text: Result<String, fmt::Error>) -> Response {
    match text {
        Ok(text) => ([(header::CONTENT_TYPE, CONTENT_TYPE)], text).into_response(),
        Err(e) => {
            tracing::error!(error = %e, "cannot encode the metrics");
            (StatusCode::INTERNAL_SERVER_ERROR, "cannot encode the metrics\n").into_response()
        }
    }
}

/// What `/metrics/monitors` reports about one monitor.
#[derive(Debug)]
struct MonitorStatus {
    monitor: Monitor,
    health: Health,
    latest: Option<Beat>,
}

/// Every monitor with its health and latest beat.
async fn load(store: &Store) -> valycheck_store::Result<Vec<MonitorStatus>> {
    list::per_monitor(store.monitors().await?, |monitor| async move {
        let health = store.state(&monitor.id).await?.unwrap_or(Health::Up);
        let latest = store.latest_beats(&monitor.id, 1).await?.into_iter().next();
        Ok(MonitorStatus { monitor, health, latest })
    })
    .await
}

fn render_monitors(statuses: Vec<MonitorStatus>) -> Result<String, fmt::Error> {
    let mut registry = Registry::default();
    registry.register_collector(Box::new(MonitorsCollector(statuses)));
    let mut out = String::new();
    encode(&mut out, &registry)?;
    Ok(out)
}

/// The monitors as seen at one scrape.
#[derive(Debug)]
struct MonitorsCollector(Vec<MonitorStatus>);

/// A series' labels, in order.
type SeriesLabels = Vec<(String, String)>;

/// The health states, as the `state` label spells them: one per kind of
/// health, so a new kind gets its series.
fn states() -> impl Iterator<Item = &'static str> {
    HEALTHS.into_iter().map(health_name)
}

/// A monitor's labels: `monitor`, `kind`, then its own under their
/// Prometheus names. A label whose name is reserved or already taken is left
/// out (the config rejects those), so a scrape never has duplicate names.
fn series_labels(monitor: &Monitor) -> SeriesLabels {
    let mut labels = vec![
        ("monitor".to_owned(), monitor.name.clone()),
        ("kind".to_owned(), monitor.check.kind().to_owned()),
    ];
    for (name, value) in &monitor.labels {
        let name = label_name(name);
        let taken = RESERVED_LABELS.contains(&name.as_ref())
            || name.starts_with("__")
            || labels.iter().any(|(n, _)| *n == name);
        if !taken {
            labels.push((name.into_owned(), value.clone()));
        }
    }
    labels
}

fn seconds_since_epoch(at: jiff::Timestamp) -> f64 {
    at.as_duration().as_secs_f64()
}

impl Collector for MonitorsCollector {
    fn encode(&self, mut encoder: DescriptorEncoder<'_>) -> Result<(), fmt::Error> {
        let series: Vec<(SeriesLabels, &MonitorStatus)> =
            self.0.iter().map(|s| (series_labels(&s.monitor), s)).collect();
        let latest = |pick: fn(&Beat) -> Option<f64>| {
            series.iter().filter_map(move |(labels, s)| {
                Some((labels.clone(), s.latest.as_ref().and_then(pick)?))
            })
        };

        gauges(
            &mut encoder,
            "valycheck_monitor_up",
            "Whether the monitor's latest check passed (1) or failed (0).",
            latest(|b| Some(if b.outcome.verdict == Verdict::Up { 1.0 } else { 0.0 })),
        )?;
        let health = series.iter().flat_map(|(labels, s)| {
            states().map(move |state| {
                let mut labels = labels.clone();
                labels.push(("state".to_owned(), state.to_owned()));
                (labels, if state == health_name(s.health) { 1.0 } else { 0.0 })
            })
        });
        gauges(
            &mut encoder,
            "valycheck_monitor_health",
            "The monitor's current health: 1 for its state, 0 for the others.",
            health,
        )?;
        gauges(
            &mut encoder,
            "valycheck_monitor_response_seconds",
            "How long the monitor's latest check took.",
            latest(|b| b.outcome.latency.map(|l| l.as_secs_f64())),
        )?;
        gauges(
            &mut encoder,
            "valycheck_monitor_cert_expiry_timestamp_seconds",
            "When the TLS certificate the latest check saw expires, in seconds since the epoch.",
            latest(|b| b.outcome.cert_expires_at.map(seconds_since_epoch)),
        )?;
        gauges(
            &mut encoder,
            "valycheck_monitor_last_check_timestamp_seconds",
            "When the monitor's latest check ran, in seconds since the epoch.",
            latest(|b| Some(seconds_since_epoch(b.at))),
        )
    }
}

/// Encodes one gauge family with a series per item of `values`, in order.
fn gauges(
    encoder: &mut DescriptorEncoder<'_>,
    name: &str,
    help: &str,
    values: impl Iterator<Item = (SeriesLabels, f64)>,
) -> Result<(), fmt::Error> {
    let mut family = encoder.encode_descriptor(name, help, None, MetricType::Gauge)?;
    for (labels, value) in values {
        ConstGauge::new(value).encode(family.encode_family(&labels)?)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
