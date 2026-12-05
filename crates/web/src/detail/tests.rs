use std::collections::BTreeMap;
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use jiff::SignedDuration;
use tower::ServiceExt;
use valycheck_core::{
    Check, FollowRedirects, Health, HttpCheck, Method, Outcome, TlsPolicy, Verdict,
};

use super::*;
use crate::test_support::{monitor, state};
use crate::views::monitor_form::monitor_path;

async fn get(state: &AppState, uri: &str) -> (StatusCode, String) {
    let request = Request::get(uri).body(Body::empty()).unwrap();
    let response = routes().with_state(state.clone()).oneshot(request).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

fn http(name: &str) -> Monitor {
    Monitor {
        check: Check::Http(HttpCheck {
            url: "https://example.com/".to_owned(),
            method: Method::default(),
            headers: BTreeMap::new(),
            timeout: HttpCheck::DEFAULT_TIMEOUT,
            tls: TlsPolicy::default(),
            follow_redirects: FollowRedirects::default(),
            assertions: Vec::new(),
        }),
        ..monitor(name)
    }
}

fn ago(now: Timestamp, seconds: i64) -> Timestamp {
    now.checked_sub(SignedDuration::from_secs(seconds)).unwrap()
}

fn beat(monitor: &Monitor, at: Timestamp, verdict: Verdict, health: Health, ms: u64) -> Beat {
    let outcome =
        Outcome { verdict, latency: Some(Duration::from_millis(ms)), cert_expires_at: None };
    Beat { monitor: monitor.id.clone(), at, outcome, health }
}

fn rows(html: &str) -> usize {
    html.matches(r#"<td class="time">"#).count()
}

#[tokio::test]
async fn detail_shows_health_cert_charts_and_beats() {
    let (state, _dir) = state().await;
    let store = &state.store;
    let api = http("my api");
    store.insert_monitor(&api).await.unwrap();
    let now = Timestamp::now();
    // Both beats in the last complete 15-minute bar, whatever the wall clock says,
    // so that bar is degraded (half up) rather than one down bar and one up bar.
    let bar = 15 * 60;
    let into_bar = now.as_second().rem_euclid(bar);
    let down = Verdict::Down { reason: "status 503 not in 2xx".to_owned() };
    store
        .append_beat(&beat(
            &api,
            ago(now, into_bar + bar - 60),
            down,
            Health::Pending { attempt: 1 },
            7,
        ))
        .await
        .unwrap();
    let mut up = beat(&api, ago(now, into_bar + bar - 6 * 60), Verdict::Up, Health::Up, 42);
    up.outcome.cert_expires_at =
        Some(now.checked_add(SignedDuration::from_hours(30 * 24 + 1)).unwrap());
    store.append_beat(&up).await.unwrap();
    store.roll_up(now).await.unwrap();

    let path = monitor_path(&api.id);
    assert_eq!(path, "/monitors/my%20api");
    let (status, html) = get(&state, &path).await;
    assert_eq!(status, StatusCode::OK, "{html}");
    assert!(html.contains("<h1>my api</h1>"), "{html}");
    assert!(
        html.contains(r#"hx-ext="sse" sse-connect="/monitors/events?monitor=my%20api""#),
        "{html}"
    );
    assert!(html.contains(r#"href="/monitors/my%20api/edit""#), "{html}");
    // Status: the latest beat's.
    assert!(html.contains(r#"sse-swap="status""#), "{html}");
    assert!(html.contains(r#"<span class="badge badge-up">Up</span>"#), "{html}");
    assert!(html.contains("(in 30 days)"), "{html}");
    // Charts: the default range, from the minutely rollups.
    assert!(html.contains(r#"aria-current="page">24h</a>"#), "{html}");
    assert!(html.contains(r#"hx-get="/monitors/my%20api/charts?range=7d""#), "{html}");
    assert!(html.contains("50.00%"), "{html}");
    assert!(html.contains("uptime-bars"), "{html}");
    assert!(html.contains("bar bar-degraded"), "{html}");
    assert!(html.contains("spark-"), "{html}");
    // Beats, newest first, on the live first page.
    assert_eq!(rows(&html), 2, "{html}");
    assert!(html.contains(r#"<tbody sse-swap="beat" hx-swap="afterbegin">"#), "{html}");
    assert!(html.find("42 ms") < html.find("status 503 not in 2xx"), "{html}");
    assert!(html.contains("Pending (1)"), "{html}");
    assert!(!html.contains("Older"), "{html}");
}

#[tokio::test]
async fn a_tcp_monitor_shows_no_certificate() {
    let (state, _dir) = state().await;
    let db = monitor("db");
    state.store.insert_monitor(&db).await.unwrap();
    let (status, html) = get(&state, "/monitors/db").await;
    assert_eq!(status, StatusCode::OK);
    assert!(!html.contains("Certificate"), "{html}");
    assert!(html.contains("badge-none"), "{html}");
    assert!(html.contains("No checks on this page."), "{html}");
}

#[tokio::test]
async fn unknown_monitor_is_not_found() {
    let (state, _dir) = state().await;
    for uri in ["/monitors/nope", "/monitors/nope/charts?range=7d", "/monitors/nope/beats?page=2"] {
        let (status, html) = get(&state, uri).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
        assert!(html.contains("There is no such monitor."), "{html}");
    }
}

#[tokio::test]
async fn range_switch_reads_rollups_only() {
    let (state, _dir) = state().await;
    let store = &state.store;
    let api = monitor("api");
    store.insert_monitor(&api).await.unwrap();
    let now = Timestamp::now();
    // Ten passing checks three hours ago, rolled up, their raw beats then
    // pruned: only the rollups know them.
    for minute in 0..10 {
        let at = ago(now, 3 * 3600 - minute * 60);
        store.append_beat(&beat(&api, at, Verdict::Up, Health::Up, 100)).await.unwrap();
    }
    store.roll_up(now).await.unwrap();
    store.prune(now, Duration::ZERO).await.unwrap();
    // A failure just now is raw only: not rolled up yet.
    let down = Verdict::Down { reason: "refused".to_owned() };
    store.append_beat(&beat(&api, ago(now, 60), down, Health::Down, 5)).await.unwrap();

    for range in ["24h", "7d", "30d"] {
        let (status, html) = get(&state, &format!("/monitors/api/charts?range={range}")).await;
        assert_eq!(status, StatusCode::OK, "{html}");
        assert!(
            html.starts_with(r#"<section class="detail-charts" id="charts">"#),
            "a fragment: {html}"
        );
        let current = format!(r#"aria-current="page">{range}</a>"#);
        assert!(html.contains(&current), "{range}: {html}");
        assert!(html.contains("100%"), "{range}: {html}");
        assert!(html.contains("bar bar-up"), "{range}: {html}");
        assert!(!html.contains("bar bar-down"), "{range}: raw beats are not read: {html}");
        assert!(html.contains("100 ms"), "{range}: {html}");
    }
    // The bar counts of each range.
    let (_, day) = get(&state, "/monitors/api/charts?range=24h").await;
    let (_, week) = get(&state, "/monitors/api/charts?range=7d").await;
    let (_, month) = get(&state, "/monitors/api/charts?range=30d").await;
    assert_eq!(day.matches("<rect ").count(), 96);
    assert_eq!(week.matches("<rect ").count(), 84);
    assert_eq!(month.matches("<rect ").count(), 90);
    // An unknown range is the default one.
    let (_, html) = get(&state, "/monitors/api/charts?range=1y").await;
    assert!(html.contains(r#"aria-current="page">24h</a>"#), "{html}");
    // The beats table reads raw beats: only the recent one is left.
    let (_, html) = get(&state, "/monitors/api/beats").await;
    assert_eq!(rows(&html), 1, "{html}");
}

#[tokio::test]
async fn beats_are_paginated() {
    let (state, _dir) = state().await;
    let api = monitor("api");
    state.store.insert_monitor(&api).await.unwrap();
    let now = Timestamp::now();
    for n in 0..30_u64 {
        let at = ago(now, i64::try_from(n).unwrap());
        state.store.append_beat(&beat(&api, at, Verdict::Up, Health::Up, n + 1)).await.unwrap();
    }

    let (_, first) = get(&state, "/monitors/api?page=nope").await;
    assert_eq!(rows(&first), 25, "{first}");
    assert!(first.contains(">1 ms<"), "newest first: {first}");
    assert!(
        first.contains(
            r#"<a class="btn" href="/monitors/api?page=2" data-variant="outline" data-size="sm" hx-get="/monitors/api/beats?page=2""#,
        ),
        "{first}"
    );
    assert!(!first.contains("Newer"), "{first}");

    let (status, second) = get(&state, "/monitors/api/beats?page=2").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        second.starts_with(r#"<section class="detail-beats" id="beats">"#),
        "a fragment: {second}"
    );
    assert_eq!(rows(&second), 5, "{second}");
    assert!(second.contains(">26 ms<") && second.contains(">30 ms<"), "{second}");
    assert!(second.contains("Newer") && !second.contains("Older"), "{second}");
    assert!(!second.contains("sse-swap"), "only the first page grows live: {second}");

    let (_, past) = get(&state, "/monitors/api/beats?page=3").await;
    assert_eq!(rows(&past), 0, "{past}");
    assert!(past.contains("No checks on this page."), "{past}");
}

#[test]
fn range_params_round_trip() {
    for range in Range::ALL {
        assert_eq!(Range::parse(range.param()), Some(range));
        let width = range.bar_seconds().saturating_mul(range.bars());
        let span = i64::try_from(range.chart_range().bucket_width().as_secs()).unwrap();
        assert_eq!(range.bar_seconds() % span, 0, "{range:?}: bars hold whole buckets");
        assert_eq!(86_400 % range.bar_seconds(), 0, "{range:?}: bars align to days");
        assert!([86_400, 7 * 86_400, 30 * 86_400].contains(&width), "{range:?}");
    }
    assert_eq!(Range::parse("1y"), None);
}
