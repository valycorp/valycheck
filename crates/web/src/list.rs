//! `GET /`: the monitor list, and the rows it and the live stream render.

use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use jiff::Timestamp;
use maud::Markup;
use valycheck_core::{Health, Monitor, MonitorId, Rollup};
use valycheck_store::{ChartRange, Store};

use crate::views::charts::Bucket;
use crate::views::monitors::{self, EVENTS_URL, Row};
use crate::{AppState, sse, views};

/// Seconds in an hour, the width of one uptime bar on the list.
const HOUR_S: i64 = 3600;
/// Uptime bars per row: one per hour of the last day.
const HOURS: i64 = 24;

/// The list page and its live stream.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/", get(list)).route(EVENTS_URL, get(sse::events))
}

/// `GET /`: every monitor, grouped by labels.
async fn list(State(state): State<AppState>) -> Result<Markup, (StatusCode, Markup)> {
    match rows(&state.store, Timestamp::now()).await {
        Ok(rows) => Ok(monitors::list(&rows)),
        Err(e) => {
            tracing::error!("cannot list monitors: {e}");
            Err(views::error_page(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Something went wrong on our side.",
            ))
        }
    }
}

/// A monitor's health and last latency, wherever they came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Status {
    pub health: Option<Health>,
    pub latency: Option<Duration>,
}

impl Status {
    /// The status as stored: the current health and the latest beat's latency.
    pub async fn stored(store: &Store, id: &MonitorId) -> valycheck_store::Result<Self> {
        let health = store.state(id).await?;
        let latest = store.latest_beats(id, 1).await?;
        Ok(Self { health, latency: latest.first().and_then(|beat| beat.outcome.latency) })
    }
}

/// Every stored monitor's row, as stored at `now`.
pub(crate) async fn rows(store: &Store, now: Timestamp) -> valycheck_store::Result<Vec<Row>> {
    let mut rows = Vec::new();
    for monitor in store.monitors().await? {
        let status = Status::stored(store, &monitor.id).await?;
        rows.push(row(store, &monitor, status, now).await?);
    }
    Ok(rows)
}

/// `monitor`'s row with `status`, and its last day from the minutely rollups.
pub(crate) async fn row(
    store: &Store,
    monitor: &Monitor,
    status: Status,
    now: Timestamp,
) -> valycheck_store::Result<Row> {
    let buckets = store.rollups(&monitor.id, ChartRange::Day, now).await?;
    let mut day = Rollup::default();
    for bucket in &buckets {
        day.merge(&bucket.rollup);
    }
    Ok(Row {
        id: monitor.id.clone(),
        name: monitor.name.clone(),
        labels: monitor.labels.clone(),
        health: status.health,
        latency: status.latency,
        uptime: day.uptime_percent(),
        hours: hours(&buckets, now),
    })
}

/// Minutely buckets merged into the 24 hours ending with the current one,
/// oldest first; an hour with no buckets is a gap.
fn hours(buckets: &[valycheck_store::Bucket], now: Timestamp) -> Vec<Bucket> {
    spans(buckets, now, HOUR_S, HOURS)
}

/// Rollup buckets merged into `count` UTC-aligned spans of `width_s`
/// seconds ending with the span holding `now`, oldest first; a span with no
/// buckets is a gap. Buckets outside the spans are dropped.
pub(crate) fn spans(
    buckets: &[valycheck_store::Bucket],
    now: Timestamp,
    width_s: i64,
    count: i64,
) -> Vec<Bucket> {
    let width_s = width_s.max(1);
    let first = now
        .as_second()
        .div_euclid(width_s)
        .saturating_sub(count.saturating_sub(1))
        .saturating_mul(width_s);
    let mut spans: Vec<Bucket> = (0..count)
        .map(|i| Bucket {
            start: Timestamp::from_second(first.saturating_add(i.saturating_mul(width_s)))
                .unwrap_or(now),
            rollup: Rollup::default(),
        })
        .collect();
    for bucket in buckets {
        let index = bucket.start.as_second().saturating_sub(first).div_euclid(width_s);
        if let Some(span) = usize::try_from(index).ok().and_then(|i| spans.get_mut(i)) {
            span.rollup.merge(&bucket.rollup);
        }
    }
    spans
}

#[cfg(test)]
mod tests {
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;
    use valycheck_core::{Beat, Labels, Outcome, Verdict};

    use super::*;
    use crate::test_support::{monitor, state};

    #[test]
    fn hours_merge_minutes_and_keep_gaps() {
        // 2026-01-01T12:30:00Z.
        let now = Timestamp::from_second(1_767_270_600).unwrap();
        let at = |s: i64| Timestamp::from_second(1_767_270_600 + s).unwrap();
        let up = Rollup { up: 1, ..Rollup::default() };
        let buckets = [
            valycheck_store::Bucket { start: at(-30 * 60), rollup: up },
            valycheck_store::Bucket { start: at(-29 * 60), rollup: up },
            valycheck_store::Bucket { start: at(-25 * HOUR_S), rollup: up },
        ];
        let hours = hours(&buckets, now);
        assert_eq!(hours.len(), 24);
        assert_eq!(hours[0].start, Timestamp::from_second(1_767_186_000).unwrap());
        assert_eq!(hours[23].rollup.up, 2);
        assert_eq!(hours.iter().map(|h| h.rollup.up).sum::<u32>(), 2, "older than 24h is dropped");
    }

    #[tokio::test]
    async fn list_renders_grouped_rows_with_status_latency_and_uptime() {
        let (state, _dir) = state().await;
        let store = state.store.clone();
        let mut api = monitor("api");
        api.labels = Labels::from([("team".to_owned(), "core".to_owned())]);
        store.insert_monitor(&api).await.unwrap();
        store.insert_monitor(&monitor("db <primary>")).await.unwrap();
        let now = Timestamp::now();
        let beat = Beat {
            monitor: api.id.clone(),
            at: now.checked_sub(jiff::SignedDuration::from_mins(10)).unwrap(),
            outcome: Outcome {
                verdict: Verdict::Up,
                latency: Some(Duration::from_millis(42)),
                cert_expires_at: None,
            },
            health: Health::Up,
        };
        store.append_beat(&beat).await.unwrap();
        store.roll_up(now).await.unwrap();

        let app = routes().with_state(state);
        let response = app.oneshot(Request::get("/").body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let html = String::from_utf8(body.to_vec()).unwrap();

        assert!(html.contains(r#"<span class="label">team=core</span>"#), "{html}");
        assert!(html.contains("No labels"), "{html}");
        assert!(html.find("team=core") < html.find("No labels"), "unlabelled group last");
        let api_row = format!(
            r#"<tr id="{0}" sse-swap="{0}" hx-swap="outerHTML">"#,
            monitors::dom_id(&api.id)
        );
        assert!(html.contains(&api_row), "{html}");
        assert!(
            html.contains(r#"<td class="name"><a href="/monitors/api">api</a></td>"#),
            "{html}"
        );
        assert!(html.contains(r#"<span class="pill pill-up">Up</span>"#), "{html}");
        assert!(html.contains("42 ms"), "{html}");
        assert!(html.contains("100%"), "{html}");
        assert!(html.contains("db &lt;primary&gt;"), "names are escaped: {html}");
        assert!(html.contains(r#"<span class="pill pill-none">No data</span>"#), "{html}");
        assert!(html.contains(r#"hx-ext="sse" sse-connect="/monitors/events""#), "{html}");
    }
}
