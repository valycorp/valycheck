//! `GET /`: the monitor list, and the rows it and the live stream render.
//!
//! The query picks the [`ListView`]: each `label` is a filter in matcher
//! syntax (`env=prod`, `team!=core`; an empty one is ignored), and `group`
//! names the label to group by (empty or absent: by label set).

use std::collections::BTreeSet;
use std::time::Duration;

use axum::Router;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::routing::get;
use futures_util::{StreamExt as _, TryStreamExt as _, stream};
use jiff::Timestamp;
use maud::Markup;
use valycheck_core::{Health, Monitor, MonitorId, Rollup};
use valycheck_notify::MatcherError;
use valycheck_store::{ChartRange, Store, UnloadableMonitor};

use crate::views::charts::Bucket;
use crate::views::monitors::{self, EVENTS_URL, Grouping, ListView, Row};
use crate::views::{Flash, FlashKind};
use crate::{AppState, sse, views};

/// Seconds in an hour, the width of one uptime bar on the list.
const HOUR_S: i64 = 3600;
/// Uptime bars per row: one per hour of the last day.
const HOURS: i64 = 24;

/// How many monitors' reads a page runs at once. The reads of one monitor
/// are independent of another's, so they overlap; the bound leaves most of
/// the store's connections (ten in SQLite's pool) to the scheduler's writes.
const READ_FANOUT: usize = 4;

/// `read` applied to each of `items`, up to [`READ_FANOUT`] at once, with
/// the results in the order of `items`.
///
/// # Errors
///
/// The first error a read returns; the reads still running are dropped.
pub(crate) async fn per_monitor<I, T, F, Fut>(items: I, read: F) -> valycheck_store::Result<Vec<T>>
where
    I: IntoIterator,
    F: FnMut(I::Item) -> Fut,
    Fut: Future<Output = valycheck_store::Result<T>>,
{
    stream::iter(items).map(read).buffered(READ_FANOUT).try_collect().await
}

/// `buckets` merged into one rollup, such as a day's uptime.
pub(crate) fn merged(buckets: &[valycheck_store::Bucket]) -> Rollup {
    let mut total = Rollup::default();
    for bucket in buckets {
        total.merge(&bucket.rollup);
    }
    total
}

/// The list page and its live stream.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/", get(list)).route(EVENTS_URL, get(sse::events))
}

/// `GET /[?label=<matcher>...][&group=<label>]`: the monitors the filters
/// select, grouped.
async fn list(
    State(state): State<AppState>,
    Query(query): Query<Vec<(String, String)>>,
) -> Result<Markup, (StatusCode, Markup)> {
    let view =
        view(query).map_err(|e| views::error_page(StatusCode::BAD_REQUEST, &e.to_string()))?;
    let failed = |e| views::internal("cannot list monitors", e);
    let rows = rows(&state.store, Timestamp::now()).await.map_err(failed)?;
    let unloadable = state.store.unloadable_monitors().await.map_err(failed)?;
    let names: BTreeSet<&str> =
        rows.iter().flat_map(|row| row.labels.keys().map(String::as_str)).collect();
    let names: Vec<&str> = names.into_iter().collect();
    let deletable: Vec<MonitorId> = unloadable.iter().filter_map(|u| u.id.clone()).collect();
    Ok(monitors::list(&rows, &view, &names, unloadable_flash(&unloadable).as_ref(), &deletable))
}

/// The error flash naming each stored monitor that no longer loads, and so
/// is not on the list and does not run, such as one an older version stored
/// under rules that have since been tightened: without it the monitor would
/// vanish with only a log line. `None` when every monitor loads.
fn unloadable_flash(unloadable: &[UnloadableMonitor]) -> Option<Flash> {
    if unloadable.is_empty() {
        return None;
    }
    let reasons: Vec<String> = unloadable.iter().map(|u| u.error.to_string()).collect();
    Some(Flash::new(
        FlashKind::Error,
        format!(
            "Stored monitors that no longer load are not running; delete each below and add \
             it again, or fix its row in the database: {}",
            reasons.join("; ")
        ),
    ))
}

/// The view a query asks for.
///
/// # Errors
///
/// Why a `label` filter is not a valid matcher.
fn view(query: Vec<(String, String)>) -> Result<ListView, MatcherError> {
    let mut view = ListView::default();
    for (key, value) in query {
        match key.as_str() {
            "label" if value.trim().is_empty() => {}
            "label" => {
                let matcher = value.parse()?;
                if !view.filters.contains(&matcher) {
                    view.filters.push(matcher);
                }
            }
            "group" if value.trim().is_empty() => view.grouping = Grouping::LabelSet,
            "group" => view.grouping = Grouping::Label(value),
            _ => {}
        }
    }
    Ok(view)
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
    per_monitor(store.monitors().await?, |monitor| async move {
        let status = Status::stored(store, &monitor.id).await?;
        row(store, &monitor, status, now).await
    })
    .await
}

/// `monitor`'s row with `status`, and its last day from the minutely rollups.
pub(crate) async fn row(
    store: &Store,
    monitor: &Monitor,
    status: Status,
    now: Timestamp,
) -> valycheck_store::Result<Row> {
    let buckets = store.rollups(&monitor.id, ChartRange::Day, now).await?;
    let day = merged(&buckets);
    Ok(Row {
        id: monitor.id.clone(),
        name: monitor.name().to_owned(),
        labels: monitor.labels().clone(),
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
    fn unloadable_monitors_are_named_in_an_error_flash() {
        assert_eq!(unloadable_flash(&[]), None);
        let corrupt = UnloadableMonitor {
            id: Some(MonitorId::new("ui-1")),
            error: valycheck_store::Error::Corrupt {
                row: Some(valycheck_store::CorruptRow {
                    table: "monitors",
                    key: "id = 'ui-1'".into(),
                }),
                column: "check_json",
                reason: "header name \"A B\" is not valid".into(),
            },
        };
        let flash = unloadable_flash(&[corrupt]).unwrap();
        assert_eq!(flash.kind, FlashKind::Error);
        assert!(flash.message.contains("not running"), "{}", flash.message);
        assert!(
            flash.message.contains(r#"where id = 'ui-1': header name "A B""#),
            "{}",
            flash.message
        );
        let ids = [MonitorId::new("ui-1")];
        let page = monitors::list(&[], &ListView::default(), &[], Some(&flash), &ids).into_string();
        assert!(page.contains("alert-error"), "{page}");
        assert!(page.contains(r#"action="/monitors/ui-1/delete""#), "{page}");
    }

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

    #[test]
    fn group_keeps_the_label_name_as_given() {
        let group =
            |value: &str| view(vec![("group".to_owned(), value.to_owned())]).unwrap().grouping;
        assert_eq!(group(" team "), Grouping::Label(" team ".to_owned()));
        assert_eq!(group("  "), Grouping::LabelSet);
    }

    #[tokio::test]
    async fn list_renders_grouped_rows_with_status_latency_and_uptime() {
        let (state, _dir) = state().await;
        let store = state.store.clone();
        let mut api = monitor("api").into_parts();
        api.labels = Labels::from([("team".to_owned(), "core".to_owned())]);
        let api = Monitor::new(api).unwrap();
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

        assert!(
            html.contains(r#"<a class="badge" data-variant="outline" href="/?label=team%3D%22core%22" title="Show only this label">team=core</a>"#),
            "{html}"
        );
        assert!(html.contains(r#"<span class="badge badge-up">All up</span>"#), "{html}");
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
        assert!(html.contains(r#"<span class="badge badge-up">Up</span>"#), "{html}");
        assert!(html.contains("42 ms"), "{html}");
        assert!(html.contains("100%"), "{html}");
        assert!(html.contains("db &lt;primary&gt;"), "names are escaped: {html}");
        assert!(html.contains(r#"<span class="badge badge-none">No data</span>"#), "{html}");
        assert!(html.contains(r#"hx-ext="sse" sse-connect="/monitors/events""#), "{html}");
    }

    /// The list page at `uri`, over monitors with these labels and healths.
    async fn page(uri: &str, monitors: Fleet<'_>) -> (StatusCode, String) {
        let (state, _dir) = state().await;
        for &(name, labels, health) in monitors {
            let mut m = monitor(name).into_parts();
            m.labels = labels.iter().map(|&(k, v)| (k.to_owned(), v.to_owned())).collect();
            let m = Monitor::new(m).unwrap();
            state.store.insert_monitor(&m).await.unwrap();
            state.store.set_state(&m.id, health).await.unwrap();
        }
        let app = routes().with_state(state);
        let response = app.oneshot(Request::get(uri).body(Body::empty()).unwrap()).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, String::from_utf8(body.to_vec()).unwrap())
    }

    type Fleet<'a> = &'a [(&'a str, &'a [(&'a str, &'a str)], Health)];

    const FLEET: Fleet<'static> = &[
        ("api", &[("team", "core"), ("env", "prod")], Health::Up),
        ("web", &[("team", "core"), ("env", "dev")], Health::Down),
        ("db", &[("team", "data"), ("env", "prod")], Health::Up),
        ("cron", &[], Health::Up),
    ];

    fn shows(html: &str, name: &str) -> bool {
        html.contains(&format!(r#"<a href="/monitors/{name}">{name}</a>"#))
    }

    fn groups(html: &str) -> Vec<&str> {
        html.split(r#"<section class="monitor-group">"#).skip(1).collect()
    }

    #[tokio::test]
    async fn label_filters_narrow_the_list() {
        let (status, html) = page("/?label=env%3Dprod&label=", FLEET).await;
        assert_eq!(status, StatusCode::OK);
        assert!(shows(&html, "api") && shows(&html, "db"), "{html}");
        assert!(!shows(&html, "web") && !shows(&html, "cron"), "{html}");
        let hidden = r#"<input type="hidden" name="label" value="env=&quot;prod&quot;">"#;
        assert!(html.contains(hidden), "the form keeps the filter: {html}");
        let remove = r#"<a href="/" aria-label="Remove env=&quot;prod&quot;">×</a>"#;
        assert!(html.contains(remove), "{html}");

        let (_, html) = page("/?label=env%3Dprod&label=team%21%3Dcore", FLEET).await;
        assert!(shows(&html, "db") && !shows(&html, "api"), "every filter applies: {html}");

        let (_, html) = page("/?label=env%3Dstaging", FLEET).await;
        assert!(html.contains("No monitors match these filters."), "{html}");
    }

    #[tokio::test]
    async fn an_invalid_filter_is_a_bad_request() {
        let (status, html) = page("/?label=env", FLEET).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(html.contains("invalid matcher"), "{html}");
    }

    #[tokio::test]
    async fn grouping_by_a_label_rolls_each_group_up() {
        let (status, html) = page("/?group=team", FLEET).await;
        assert_eq!(status, StatusCode::OK);
        let groups = groups(&html);
        assert_eq!(groups.len(), 3, "{html}");
        assert!(groups[0].contains(">team=core</a>"), "{}", groups[0]);
        assert!(groups[0].contains(r#"<span class="badge badge-down">Partial outage</span>"#));
        assert!(groups[0].contains("1/2 up"), "{}", groups[0]);
        assert!(shows(groups[0], "api") && shows(groups[0], "web"));
        assert!(groups[1].contains(">team=data</a>") && groups[1].contains("All up"));
        assert!(shows(groups[1], "db"));
        assert!(
            groups[2]
                .contains(r#"No <span class="badge" data-variant="outline">team</span> label"#),
            "{}",
            groups[2]
        );
        assert!(shows(groups[2], "cron"));
        assert!(html.contains(r#"<option value="team" selected>team</option>"#), "{html}");
        let link = r#"href="/?label=team%3D%22core%22&amp;group=team""#;
        assert!(html.contains(link), "a group's label links to its filter: {html}");
    }

    #[tokio::test]
    async fn filters_and_grouping_combine() {
        let (_, html) = page("/?label=env%3Dprod&group=team", FLEET).await;
        let groups = groups(&html);
        assert_eq!(groups.len(), 2, "{html}");
        assert!(groups[0].contains("All up") && shows(groups[0], "api"));
        assert!(shows(groups[1], "db"));
        assert!(!shows(&html, "web"), "{html}");
    }
}
