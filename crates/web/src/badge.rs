//! Public SVG badges for monitors that opt in (`badges = true`). A monitor
//! that has not opted in answers `404`, as one that does not exist, so badges
//! reveal no other monitor's name or id.
//!
//! Each badge is drawn at most once per [`TTL`] and served from [`BadgeCache`]
//! meanwhile; nothing else invalidates it. Past [`MAX_BADGES`] keys, expired
//! keys are dropped (every key when none has), so unknown ids cannot grow it.

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use jiff::Timestamp;
use valycheck_core::{Health, Monitor, MonitorId, Rollup};
use valycheck_store::{ChartRange, Store};

use crate::views::badge::{Color, badge};
use crate::views::monitors::{format_latency, format_percent};
use crate::{AppState, list};

const RANGES: [(&str, ChartRange); 4] = [
    ("24h", ChartRange::Day),
    ("7d", ChartRange::Week),
    ("30d", ChartRange::Month),
    ("1y", ChartRange::Year),
];

const CACHE: &str = "max-age=60";

/// How long a drawn badge is served before the store is read again.
const TTL: Duration = Duration::from_secs(60);

const MAX_BADGES: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    Status,
    Uptime { name: &'static str, range: ChartRange },
    Response,
}

type Key = (MonitorId, Kind);

/// The drawn SVG, or `None` when its monitor has no public badges.
type Drawn = Option<Bytes>;

type Slot = Arc<tokio::sync::Mutex<Option<(Instant, Drawn)>>>;

/// The badges drawn recently, shared by every request.
#[derive(Debug, Default)]
pub(crate) struct BadgeCache(Mutex<HashMap<Key, Slot>>);

impl BadgeCache {
    fn slot(&self, key: &Key, now: Instant) -> Slot {
        #[expect(clippy::expect_used, reason = "a poisoned cache must not serve badges")]
        let mut slots = self.0.lock().expect("badge cache mutex poisoned");
        if let Some(slot) = slots.get(key) {
            return Arc::clone(slot);
        }
        if slots.len() >= MAX_BADGES {
            // A slot being drawn is locked: it is kept, and its draw lands.
            slots.retain(|_, slot| match slot.try_lock() {
                Err(_) => true,
                Ok(drawn) => {
                    drawn.as_ref().is_some_and(|(at, _)| now.saturating_duration_since(*at) < TTL)
                }
            });
            if slots.len() >= MAX_BADGES {
                slots.clear();
            }
        }
        Arc::clone(slots.entry(key.clone()).or_default())
    }

    /// `key`'s badge, redrawn once older than [`TTL`]; one draw per key at a time.
    async fn get_or_draw<F>(
        &self,
        key: &Key,
        now: impl Fn() -> Instant,
        draw: impl FnOnce() -> F,
    ) -> valycheck_store::Result<Drawn>
    where
        F: Future<Output = valycheck_store::Result<Drawn>>,
    {
        let slot = self.slot(key, now());
        let mut kept = slot.lock().await;
        if let Some((drawn_at, drawn)) = kept.as_ref()
            && now().saturating_duration_since(*drawn_at) < TTL
        {
            return Ok(drawn.clone());
        }
        let drawn = draw().await?;
        *kept = Some((now(), drawn.clone()));
        drop(kept);
        Ok(drawn)
    }
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/badge/{id}/status.svg", get(status))
        .route("/badge/{id}/uptime/{file}", get(uptime))
        .route("/badge/{id}/response.svg", get(response))
}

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
                tracing::error!(error = %e, "cannot draw a badge");
                StatusCode::INTERNAL_SERVER_ERROR
            }
        };
        let reason = status.canonical_reason().unwrap_or("Error");
        (status, [(header::CACHE_CONTROL, HeaderValue::from_static("no-store"))], reason)
            .into_response()
    }
}

/// An SVG response, under a policy that lets it run nothing if opened as a page.
struct Svg(Bytes);

impl IntoResponse for Svg {
    fn into_response(self) -> Response {
        let headers = [
            (header::CONTENT_TYPE, HeaderValue::from_static("image/svg+xml")),
            (header::CACHE_CONTROL, HeaderValue::from_static(CACHE)),
            (header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'")),
            (header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")),
        ];
        (headers, self.0).into_response()
    }
}

async fn public(store: &Store, id: &MonitorId) -> valycheck_store::Result<Option<Monitor>> {
    Ok(store.monitor(id).await?.filter(|monitor| monitor.badges))
}

async fn merged(
    store: &Store,
    id: &MonitorId,
    range: ChartRange,
    now: Timestamp,
) -> valycheck_store::Result<Rollup> {
    Ok(list::merged(&store.rollups(id, range, now).await?))
}

async fn cached(state: &AppState, id: String, kind: Kind) -> Result<Svg, Failure> {
    let key = (MonitorId::new(id), kind);
    let draw = || draw(&state.store, &key.0, kind, Timestamp::now());
    let drawn = state.badges.get_or_draw(&key, Instant::now, draw).await?;
    drawn.map(Svg).ok_or(Failure::NotFound)
}

async fn draw(
    store: &Store,
    id: &MonitorId,
    kind: Kind,
    now: Timestamp,
) -> valycheck_store::Result<Drawn> {
    let Some(monitor) = public(store, id).await? else {
        return Ok(None);
    };
    let svg = match kind {
        Kind::Status => {
            let (value, color) = match store.state(&monitor.id).await? {
                None => ("no data", Color::Grey),
                Some(Health::Up) => ("up", Color::BrightGreen),
                Some(Health::Down) => ("down", Color::Red),
                // The retry count stays private, as on status pages.
                Some(Health::Pending { .. }) => ("degraded", Color::Yellow),
                Some(Health::Maintenance) => ("maintenance", Color::Blue),
                Some(Health::Paused) => ("paused", Color::Grey),
            };
            badge(monitor.name(), value, color)
        }
        Kind::Uptime { name, range } => {
            let rollup = merged(store, &monitor.id, range, now).await?;
            let (value, color) = rollup.uptime_percent().map_or_else(
                || ("no data".to_owned(), Color::Grey),
                |p| (format_percent(p), Color::of_uptime(p)),
            );
            badge(&format!("uptime {name}"), &value, color)
        }
        Kind::Response => {
            let rollup = merged(store, &monitor.id, ChartRange::Day, now).await?;
            let (value, color) = rollup.avg_latency().map_or_else(
                || ("no data".to_owned(), Color::Grey),
                |l| (format_latency(l), Color::Blue),
            );
            badge("avg response 24h", &value, color)
        }
    };
    Ok(Some(Bytes::from(svg.into_string())))
}

async fn status(State(state): State<AppState>, Path(id): Path<String>) -> Result<Svg, Failure> {
    cached(&state, id, Kind::Status).await
}

async fn uptime(
    State(state): State<AppState>,
    Path((id, file)): Path<(String, String)>,
) -> Result<Svg, Failure> {
    let (name, range) = file
        .strip_suffix(".svg")
        .and_then(|name| RANGES.into_iter().find(|(known, _)| *known == name))
        .ok_or(Failure::NotFound)?;
    cached(&state, id, Kind::Uptime { name, range }).await
}

async fn response(State(state): State<AppState>, Path(id): Path<String>) -> Result<Svg, Failure> {
    cached(&state, id, Kind::Response).await
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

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

    /// A router over a store holding `public` (badges on, up) and `private` (off).
    async fn app() -> (Router, tempfile::TempDir) {
        let (state, dir) = state().await;
        let mut public = monitor("public");
        public.badges = true;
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
    async fn a_badge_is_served_from_memory_within_its_period() {
        let (state, _dir) = state().await;
        let mut public = monitor("public");
        public.badges = true;
        state.store.insert_monitor(&public).await.unwrap();
        state.store.set_state(&public.id, Health::Up).await.unwrap();
        let app = router(state.clone());
        let first = body(get(app.clone(), "/badge/public/status.svg").await).await;
        let unknown = get(app.clone(), "/badge/nope/status.svg").await;
        assert_eq!(unknown.status(), StatusCode::NOT_FOUND);

        // The store has changed since, yet the badge drawn is served again,
        // and the id that was unknown is not looked up again either.
        state.store.set_state(&public.id, Health::Down).await.unwrap();
        let mut nope = monitor("nope");
        nope.badges = true;
        state.store.insert_monitor(&nope).await.unwrap();
        let again = get(app.clone(), "/badge/public/status.svg").await;
        assert_eq!(again.status(), StatusCode::OK);
        assert_eq!(body(again).await, first);
        assert_eq!(get(app, "/badge/nope/status.svg").await.status(), StatusCode::NOT_FOUND);
    }

    async fn draw_counting(
        cache: &BadgeCache,
        key: &Key,
        now: Instant,
        draws: &AtomicUsize,
    ) -> Drawn {
        let draw = || async {
            draws.fetch_add(1, Ordering::SeqCst);
            tokio::task::yield_now().await;
            Ok(Some(Bytes::from("svg")))
        };
        cache.get_or_draw(key, || now, draw).await.unwrap()
    }

    #[tokio::test]
    async fn repeated_and_concurrent_requests_draw_once_per_period() {
        let cache = BadgeCache::default();
        let draws = AtomicUsize::new(0);
        let key = (MonitorId::new("a"), Kind::Status);
        let start = Instant::now();
        let requests = (0..8).map(|_| draw_counting(&cache, &key, start, &draws));
        futures_util::future::join_all(requests).await;
        assert_eq!(draws.load(Ordering::SeqCst), 1, "one draw for eight requests");
        let within = start.checked_add(TTL.checked_sub(Duration::from_secs(1)).unwrap()).unwrap();
        draw_counting(&cache, &key, within, &draws).await;
        assert_eq!(draws.load(Ordering::SeqCst), 1, "served from memory");
        draw_counting(&cache, &key, start.checked_add(TTL).unwrap(), &draws).await;
        assert_eq!(draws.load(Ordering::SeqCst), 2, "drawn again once expired");
    }

    #[tokio::test]
    async fn a_failed_draw_keeps_nothing() {
        let cache = BadgeCache::default();
        let key = (MonitorId::new("a"), Kind::Response);
        let now = Instant::now();
        let failed = cache
            .get_or_draw(
                &key,
                || now,
                || async { Err(valycheck_store::Error::NameTaken("a".to_owned())) },
            )
            .await;
        assert!(failed.is_err());
        let draws = AtomicUsize::new(0);
        draw_counting(&cache, &key, now, &draws).await;
        assert_eq!(draws.load(Ordering::SeqCst), 1, "the next request draws");
    }

    #[tokio::test]
    async fn unknown_ids_cannot_grow_the_cache_past_its_bound() {
        let cache = BadgeCache::default();
        let draws = AtomicUsize::new(0);
        let now = Instant::now();
        for i in 0..MAX_BADGES * 2 {
            let key = (MonitorId::new(format!("unknown-{i}")), Kind::Status);
            draw_counting(&cache, &key, now, &draws).await;
            assert!(cache.0.lock().unwrap().len() <= MAX_BADGES);
        }
        let later = now.checked_add(TTL).unwrap();
        draw_counting(&cache, &(MonitorId::new("fresh"), Kind::Status), later, &draws).await;
        assert!(cache.0.lock().unwrap().len() <= MAX_BADGES);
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
