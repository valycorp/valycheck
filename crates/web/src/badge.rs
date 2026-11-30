//! Public SVG badges for monitors that opt in (`badges = true`):
//!
//! - `GET /badge/{id}/status.svg`: the current health, labelled with the name;
//! - `GET /badge/{id}/uptime/{range}.svg`: uptime over `24h`, `7d`, `30d` or `1y`;
//! - `GET /badge/{id}/response.svg`: the average response time over 24 hours.
//!
//! They need no login. A monitor that has not opted in answers exactly as
//! one that does not exist, `404`, so badges reveal no other monitor's name
//! or id. Uptime and response time come from the rollups, as the charts do.

use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use jiff::Timestamp;
use maud::Markup;
use valycheck_core::{Health, Monitor, MonitorId, Rollup};
use valycheck_store::{ChartRange, Store};

use crate::AppState;
use crate::views::badge::{Color, badge};
use crate::views::monitors::{format_latency, format_percent};

/// The uptime ranges, as named in the badge's address and label.
const RANGES: [(&str, ChartRange); 4] = [
    ("24h", ChartRange::Day),
    ("7d", ChartRange::Week),
    ("30d", ChartRange::Month),
    ("1y", ChartRange::Year),
];

/// How long a client or proxy may cache a badge.
const CACHE: &str = "max-age=60";

/// The badge routes.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/badge/{id}/status.svg", get(status))
        .route("/badge/{id}/uptime/{file}", get(uptime))
        .route("/badge/{id}/response.svg", get(response))
}

/// What a badge handler answers when it has no badge to draw.
#[derive(Debug)]
enum Failure {
    /// No such monitor, its badges are private, or no such range.
    NotFound,
    /// The store failed; logged, never shown.
    Store(valycheck_store::Error),
}

impl From<valycheck_store::Error> for Failure {
    fn from(e: valycheck_store::Error) -> Self {
        Self::Store(e)
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let status = match self {
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::Store(e) => {
                tracing::error!("cannot draw a badge: {e}");
                StatusCode::INTERNAL_SERVER_ERROR
            }
        };
        let reason = status.canonical_reason().unwrap_or("Error");
        (status, [(header::CACHE_CONTROL, HeaderValue::from_static("no-store"))], reason)
            .into_response()
    }
}

/// An SVG image response. The image loads nothing and runs nothing, which
/// the policy enforces should it ever be opened as a page.
struct Svg(Markup);

impl IntoResponse for Svg {
    fn into_response(self) -> Response {
        let headers = [
            (header::CONTENT_TYPE, HeaderValue::from_static("image/svg+xml")),
            (header::CACHE_CONTROL, HeaderValue::from_static(CACHE)),
            (header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'")),
            (header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")),
        ];
        (headers, self.0.into_string()).into_response()
    }
}

/// The monitor `id` when its badges are public.
async fn public(store: &Store, id: String) -> Result<Monitor, Failure> {
    let monitor = store.monitor(&MonitorId::new(id)).await?;
    monitor.filter(|monitor| monitor.badges).ok_or(Failure::NotFound)
}

/// `range` of `id`'s rollups merged into one.
async fn merged(
    store: &Store,
    id: &MonitorId,
    range: ChartRange,
    now: Timestamp,
) -> Result<Rollup, Failure> {
    let mut total = Rollup::default();
    for bucket in store.rollups(id, range, now).await? {
        total.merge(&bucket.rollup);
    }
    Ok(total)
}

/// `GET /badge/{id}/status.svg`.
async fn status(State(state): State<AppState>, Path(id): Path<String>) -> Result<Svg, Failure> {
    let monitor = public(&state.store, id).await?;
    let (value, color) = match state.store.state(&monitor.id).await? {
        None => ("no data", Color::Grey),
        Some(Health::Up) => ("up", Color::BrightGreen),
        Some(Health::Down) => ("down", Color::Red),
        // The retry count stays private, as on status pages.
        Some(Health::Pending { .. }) => ("degraded", Color::Yellow),
        Some(Health::Maintenance) => ("maintenance", Color::Blue),
        Some(Health::Paused) => ("paused", Color::Grey),
    };
    Ok(Svg(badge(&monitor.name, value, color)))
}

/// `GET /badge/{id}/uptime/{range}.svg`.
async fn uptime(
    State(state): State<AppState>,
    Path((id, file)): Path<(String, String)>,
) -> Result<Svg, Failure> {
    let (name, range) = file
        .strip_suffix(".svg")
        .and_then(|name| RANGES.into_iter().find(|(known, _)| *known == name))
        .ok_or(Failure::NotFound)?;
    let monitor = public(&state.store, id).await?;
    let rollup = merged(&state.store, &monitor.id, range, Timestamp::now()).await?;
    let (value, color) = rollup.uptime_percent().map_or_else(
        || ("no data".to_owned(), Color::Grey),
        |p| (format_percent(p), Color::of_uptime(p)),
    );
    Ok(Svg(badge(&format!("uptime {name}"), &value, color)))
}

/// `GET /badge/{id}/response.svg`.
async fn response(State(state): State<AppState>, Path(id): Path<String>) -> Result<Svg, Failure> {
    let monitor = public(&state.store, id).await?;
    let rollup = merged(&state.store, &monitor.id, ChartRange::Day, Timestamp::now()).await?;
    let (value, color) = rollup
        .avg_latency()
        .map_or_else(|| ("no data".to_owned(), Color::Grey), |l| (format_latency(l), Color::Blue));
    Ok(Svg(badge("avg response 24h", &value, color)))
}

#[cfg(test)]
mod tests {
    use axum::body::{Body, to_bytes};
    use axum::http::Request;
    use tower::ServiceExt;

    use super::*;
    use crate::router;
    use crate::test_support::{monitor, state};

    async fn get(app: Router, uri: &str) -> Response {
        app.oneshot(Request::get(uri).body(Body::empty()).unwrap()).await.unwrap()
    }

    async fn body(response: Response) -> String {
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    /// A router over a store holding `public` (badges on, up) and
    /// `private` (badges off).
    async fn app() -> (Router, tempfile::TempDir) {
        let (state, dir) = state().await;
        let public = Monitor { badges: true, ..monitor("public") };
        state.store.insert_monitor(&public).await.unwrap();
        state.store.set_state(&public.id, Health::Up).await.unwrap();
        state.store.insert_monitor(&monitor("private")).await.unwrap();
        (router(state), dir)
    }

    #[tokio::test]
    async fn public_badges_are_svg_without_login() {
        let (app, _dir) = app().await;
        for path in [
            "status.svg",
            "uptime/24h.svg",
            "uptime/7d.svg",
            "uptime/30d.svg",
            "uptime/1y.svg",
            "response.svg",
        ] {
            let response = get(app.clone(), &format!("/badge/public/{path}")).await;
            assert_eq!(response.status(), StatusCode::OK, "{path}");
            let headers = response.headers();
            assert_eq!(headers[header::CONTENT_TYPE], "image/svg+xml", "{path}");
            assert_eq!(headers[header::CACHE_CONTROL], "max-age=60", "{path}");
            let svg = body(response).await;
            roxmltree::Document::parse(&svg).unwrap_or_else(|e| panic!("{path}: {e}"));
        }
        let svg = body(get(app.clone(), "/badge/public/status.svg").await).await;
        assert!(svg.contains("aria-label=\"public: up\""), "{svg}");
        let svg = body(get(app, "/badge/public/uptime/30d.svg").await).await;
        assert!(svg.contains("aria-label=\"uptime 30d: no data\""), "{svg}");
    }

    #[tokio::test]
    async fn private_and_unknown_monitors_are_the_same_404() {
        let (app, _dir) = app().await;
        let unknown = get(app.clone(), "/badge/nope/status.svg").await;
        assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
        let unknown = body(unknown).await;
        for path in ["status.svg", "uptime/24h.svg", "response.svg"] {
            let response = get(app.clone(), &format!("/badge/private/{path}")).await;
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
            assert_eq!(body(response).await, unknown, "{path}");
        }
        for path in ["uptime/2d.svg", "uptime/24h", "uptime/24h.png"] {
            let response = get(app.clone(), &format!("/badge/public/{path}")).await;
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
        }
    }
}
