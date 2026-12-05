//! The read-only JSON API, for scripts and dashboards:
//!
//! - `GET /api/v1/monitors`: `{"monitors": [<monitor>, ...]}`, by name.
//! - `GET /api/v1/monitors/{id}`: one `<monitor>`.
//! - `GET /api/v1/alerts`: `{"alerts": [<alert>, ...]}`, the firing alerts,
//!   oldest first.
//!
//! Each request needs `Authorization: Bearer <token>` with an API token
//! holding the `read` scope (see the tokens module); the admin's session is
//! not enough. Errors are `{"error": "<message>"}` with `401` (no or an
//! unknown token), `403` (the token lacks the scope), `404`, `405` or `500`.
//! An unknown path under `/api/` or a wrong method checks the token first,
//! like every other endpoint, so without one it reveals nothing.
//!
//! A `<monitor>` has `id`, `name`, `kind`, `source` (`file` or `ui`),
//! `interval` (such as `"30s"`), `labels`, `health` (`up`, `pending`,
//! `down`, `maintenance`, `paused`, or `null` before the first check),
//! `last_beat` (`null` or `{at, up, reason, latency_ms, cert_expires_at}`)
//! and `uptime_24h` (a percentage from the rollups, or `null`). The check
//! itself is never included: its URL may hold a password. An `<alert>` has
//! `monitor`, `fingerprint` (16 hex digits, as Alertmanager computes it),
//! `state` (`firing`), `labels`, `annotations`, `started_at` and
//! `ended_at`. Times are RFC 3339 in UTC. Fields are only ever added.

use std::collections::BTreeMap;

use axum::Router;
use axum::extract::{FromRequestParts, Path, State};
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get};
use jiff::Timestamp;
use serde::Serialize;
use valycheck_core::{Beat, Health, Labels, Monitor, MonitorId, Source, Verdict};
use valycheck_store::{ChartRange, Scope, Store, StoredAlert};

use crate::tokens::{self, Denied};
use crate::{AppState, list};

/// The API routes.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/monitors", get(monitors))
        .route("/api/v1/monitors/{id}", get(monitor))
        .route("/api/v1/alerts", get(alerts))
        // Without these an unknown path would get the HTML 404 page and a
        // wrong method an empty 405, neither of which a script can read.
        .method_not_allowed_fallback(wrong_method)
        .route("/api/{*rest}", any(unknown))
}

/// Why an API request failed, answered as JSON.
#[derive(Debug)]
pub(crate) enum ApiError {
    Denied(Denied),
    NotFound,
    NoEndpoint,
    WrongMethod,
}

impl From<Denied> for ApiError {
    fn from(denied: Denied) -> Self {
        Self::Denied(denied)
    }
}

impl From<valycheck_store::Error> for ApiError {
    fn from(e: valycheck_store::Error) -> Self {
        Self::Denied(Denied::Store(e))
    }
}

#[derive(Serialize)]
struct ErrorBody<'a> {
    error: &'a str,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, message, challenge) = match self {
            Self::Denied(Denied::Unauthenticated) => (
                StatusCode::UNAUTHORIZED,
                "a valid API token is required as Authorization: Bearer <token>",
                Some("Bearer realm=\"valycheck\""),
            ),
            Self::Denied(Denied::Forbidden) => (
                StatusCode::FORBIDDEN,
                "the API token lacks the read scope",
                Some("Bearer realm=\"valycheck\", error=\"insufficient_scope\", scope=\"read\""),
            ),
            Self::NotFound => (StatusCode::NOT_FOUND, "no such monitor", None),
            Self::NoEndpoint => (StatusCode::NOT_FOUND, "no such API endpoint", None),
            Self::WrongMethod => {
                (StatusCode::METHOD_NOT_ALLOWED, "the endpoint does not allow this method", None)
            }
            Self::Denied(Denied::Store(e)) => {
                tracing::error!(error = %e, "api request failed");
                (StatusCode::INTERNAL_SERVER_ERROR, "something went wrong on our side", None)
            }
        };
        let mut response = (status, Json(&ErrorBody { error: message })).into_response();
        if let Some(challenge) = challenge {
            response
                .headers_mut()
                .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static(challenge));
        }
        response
    }
}

/// A JSON response that no cache keeps.
struct Json<T>(T);

impl<T: Serialize> IntoResponse for Json<T> {
    fn into_response(self) -> Response {
        match serde_json::to_string(&self.0) {
            Ok(body) => (
                [
                    (header::CONTENT_TYPE, HeaderValue::from_static("application/json")),
                    (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
                ],
                body,
            )
                .into_response(),
            Err(e) => {
                tracing::error!(error = %e, "cannot encode an api response");
                StatusCode::INTERNAL_SERVER_ERROR.into_response()
            }
        }
    }
}

/// Proof that the request carries a token with the `read` scope.
#[derive(Debug)]
pub(crate) struct ReadAccess;

impl FromRequestParts<AppState> for ReadAccess {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        tokens::authorize(&state.store, tokens::bearer(&parts.headers), Scope::Read).await?;
        Ok(Self)
    }
}

#[derive(Debug, Serialize)]
struct MonitorBody {
    id: String,
    name: String,
    kind: &'static str,
    source: &'static str,
    interval: String,
    labels: Labels,
    health: Option<&'static str>,
    last_beat: Option<BeatBody>,
    uptime_24h: Option<f64>,
}

#[derive(Debug, Serialize)]
struct BeatBody {
    at: String,
    up: bool,
    reason: Option<String>,
    latency_ms: Option<f64>,
    cert_expires_at: Option<String>,
}

#[derive(Debug, Serialize)]
struct AlertBody {
    monitor: String,
    fingerprint: String,
    state: &'static str,
    labels: Labels,
    annotations: BTreeMap<String, String>,
    started_at: String,
    ended_at: Option<String>,
}

#[derive(Serialize)]
struct MonitorList {
    monitors: Vec<MonitorBody>,
}

#[derive(Serialize)]
struct AlertList {
    alerts: Vec<AlertBody>,
}

/// One health of each kind, in the order `/metrics/monitors` lists the
/// states.
pub(crate) const HEALTHS: [Health; 5] =
    [Health::Up, Health::Pending { attempt: 1 }, Health::Down, Health::Maintenance, Health::Paused];

/// A health's public name, as the API and the monitor metrics spell it.
pub(crate) const fn health_name(health: Health) -> &'static str {
    match health {
        Health::Up => "up",
        Health::Pending { .. } => "pending",
        Health::Down => "down",
        Health::Maintenance => "maintenance",
        Health::Paused => "paused",
    }
}

const fn source_name(source: Source) -> &'static str {
    match source {
        Source::File => "file",
        Source::Ui => "ui",
    }
}

fn beat_body(beat: Beat) -> BeatBody {
    let (up, reason) = match beat.outcome.verdict {
        Verdict::Up => (true, None),
        Verdict::Down { reason } => (false, Some(reason)),
    };
    BeatBody {
        at: beat.at.to_string(),
        up,
        reason,
        // Whole microseconds, so 42.5 ms reads 42.5 and not 42.500000000000004.
        latency_ms: beat.outcome.latency.map(|l| (l.as_secs_f64() * 1e6).round() / 1e3),
        cert_expires_at: beat.outcome.cert_expires_at.map(|at| at.to_string()),
    }
}

/// `monitor` as the API shows it, with its state as stored at `now`.
async fn monitor_body(
    store: &Store,
    monitor: Monitor,
    now: Timestamp,
) -> valycheck_store::Result<MonitorBody> {
    let health = store.state(&monitor.id).await?;
    let latest = store.latest_beats(&monitor.id, 1).await?.into_iter().next();
    let day = list::merged(&store.rollups(&monitor.id, ChartRange::Day, now).await?);
    Ok(MonitorBody {
        kind: monitor.check.kind(),
        source: source_name(monitor.source),
        interval: monitor.interval().to_string(),
        health: health.map(health_name),
        last_beat: latest.map(beat_body),
        uptime_24h: day.uptime_percent(),
        id: monitor.id.as_str().to_owned(),
        name: monitor.name().to_owned(),
        labels: monitor.labels().clone(),
    })
}

/// `GET /api/v1/monitors`.
async fn monitors(_: ReadAccess, State(state): State<AppState>) -> Result<Response, ApiError> {
    let now = Timestamp::now();
    let store = &state.store;
    let monitors =
        list::per_monitor(store.monitors().await?, |m| monitor_body(store, m, now)).await?;
    Ok(Json(MonitorList { monitors }).into_response())
}

/// `GET /api/v1/monitors/{id}`.
async fn monitor(
    _: ReadAccess,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let monitor = state.store.monitor(&MonitorId::new(id)).await?.ok_or(ApiError::NotFound)?;
    Ok(Json(monitor_body(&state.store, monitor, Timestamp::now()).await?).into_response())
}

fn alert_body(alert: StoredAlert) -> AlertBody {
    AlertBody {
        monitor: alert.monitor.as_str().to_owned(),
        fingerprint: format!("{:016x}", alert.fingerprint),
        state: if alert.ended_at.is_some() { "resolved" } else { "firing" },
        labels: alert.labels,
        annotations: alert.annotations,
        started_at: alert.started_at.to_string(),
        ended_at: alert.ended_at.map(|at| at.to_string()),
    }
}

/// `GET /api/v1/alerts`: the firing alerts.
async fn alerts(_: ReadAccess, State(state): State<AppState>) -> Result<Response, ApiError> {
    let alerts = state.store.open_alerts().await?.into_iter().map(alert_body).collect();
    Ok(Json(AlertList { alerts }).into_response())
}

/// Any path under `/api/` that no endpoint matches.
async fn unknown(_: ReadAccess) -> ApiError {
    ApiError::NoEndpoint
}

/// An endpoint asked with a method it does not answer; axum adds `Allow`.
async fn wrong_method(_: ReadAccess) -> ApiError {
    ApiError::WrongMethod
}

#[cfg(test)]
mod tests;
