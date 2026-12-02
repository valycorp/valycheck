use std::collections::BTreeMap;
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use jiff::Timestamp;
use tower::ServiceExt;
use valycheck_core::{
    Beat, Check, Health, HttpCheck, Labels, Monitor, MonitorId, Outcome, PingCheck, PushCheck,
    Source, TcpCheck, TlsPolicy, Verdict,
};

use valycheck_store::Scope;

use super::{Metrics, exposition, series_labels, states};
use crate::api::HEALTHS;
use crate::router;
use crate::test_support::{capture_logs, state};
use crate::tokens::issue;

/// `GET uri` on a router over `state`: the status, content type and body.
async fn get(state: crate::AppState, uri: &str) -> (StatusCode, String, String) {
    let request = Request::get(uri).body(Body::empty()).unwrap();
    let response = router(state).oneshot(request).await.unwrap();
    let status = response.status();
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .map_or_else(String::new, |v| v.to_str().unwrap().to_owned());
    let body = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, content_type, String::from_utf8(body.to_vec()).unwrap())
}

const TEXT_FORMAT: &str = "text/plain; version=0.0.4; charset=utf-8";

#[tokio::test]
async fn own_metrics_snapshot() {
    let metrics = Metrics::default();
    let tcp = Check::Tcp(TcpCheck { host: "db".to_owned(), port: 5432 });
    metrics.observe_check(&tcp, Duration::from_millis(30));
    metrics.observe_scheduler_lag(Duration::from_millis(2));
    metrics.observe_store_query("append_beat", Duration::from_micros(700));
    metrics.record_notification("oncall-mail", false);
    metrics.observe_request(&Method::GET, "/healthz", StatusCode::OK, Duration::from_millis(3));
    let (state, _dir) = state().await;

    let (status, content_type, body) = get(state.with_metrics(metrics), "/metrics").await;
    assert_eq!((status, content_type.as_str()), (StatusCode::OK, TEXT_FORMAT));
    insta::assert_snapshot!(body);
}

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(second).unwrap()
}

fn monitor(name: &str, labels: &[(&str, &str)], check: Check) -> Monitor {
    Monitor {
        id: MonitorId::new(name),
        name: name.to_owned(),
        interval: "30s".parse().unwrap(),
        retries: 0,
        labels: labels.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect(),
        source: Source::File,
        badges: false,
        check,
    }
}

fn beat(
    name: &str,
    second: i64,
    verdict: Verdict,
    latency_ms: Option<u64>,
    health: Health,
) -> Beat {
    Beat {
        monitor: MonitorId::new(name),
        at: at(second),
        outcome: Outcome {
            verdict,
            latency: latency_ms.map(Duration::from_millis),
            cert_expires_at: None,
        },
        health,
    }
}

#[tokio::test]
async fn monitors_snapshot() {
    let (state, _dir) = state().await;
    let store = &state.store;
    let api = monitor(
        "api",
        &[("team", "core"), ("app.kubernetes.io/name", "api \"v2\"")],
        Check::Http(HttpCheck {
            url: "https://api.example.com/health".to_owned(),
            method: valycheck_core::Method::Get,
            headers: BTreeMap::new(),
            timeout: "10s".parse().unwrap(),
            tls: TlsPolicy::Verify,
            follow_redirects: valycheck_core::FollowRedirects::SameHost,
            assertions: Vec::new(),
        }),
    );
    let db = monitor(
        "db",
        &[("env", "prod")],
        Check::Tcp(TcpCheck { host: "db".to_owned(), port: 5432 }),
    );
    let fresh = monitor(
        "fresh",
        &[],
        Check::Ping(PingCheck { host: "10.0.0.1".to_owned(), count: std::num::NonZero::<u8>::MIN }),
    );
    let cron = monitor("cron", &[], Check::Push(PushCheck { token: "t".to_owned(), grace: None }));
    for m in [&api, &db, &fresh, &cron] {
        store.insert_monitor(m).await.unwrap();
    }
    let mut api_beat = beat("api", 1_764_000_000, Verdict::Up, Some(120), Health::Up);
    api_beat.outcome.cert_expires_at = Some(at(1_770_000_000));
    store
        .append_beat(&beat("api", 1_763_999_970, Verdict::Up, Some(90), Health::Up))
        .await
        .unwrap();
    store.append_beat(&api_beat).await.unwrap();
    let refused = || Verdict::Down { reason: "refused".to_owned() };
    store.append_beat(&beat("db", 1_764_000_010, refused(), None, Health::Down)).await.unwrap();
    store.set_state(&cron.id, Health::Paused).await.unwrap();

    let (status, content_type, body) = get(state, "/metrics/monitors").await;
    assert_eq!((status, content_type.as_str()), (StatusCode::OK, TEXT_FORMAT));
    insta::assert_snapshot!(body);
}

#[tokio::test]
async fn requests_are_counted_by_matched_route() {
    let (state, _dir) = state().await;
    let metrics = Metrics::default();
    let state = state.with_metrics(metrics.clone());
    for uri in ["/healthz", "/healthz", "/assets/app.css", "/nope/123"] {
        get(state.clone(), uri).await;
    }
    let text = metrics.encode().unwrap();
    for line in [
        "valycheck_http_requests_total{method=\"GET\",route=\"/healthz\",status=\"200\"} 2",
        "valycheck_http_requests_total{method=\"GET\",route=\"/assets/{*path}\",status=\"200\"} 1",
        "valycheck_http_requests_total{method=\"GET\",route=\"unmatched\",status=\"303\"} 1",
        "valycheck_http_request_duration_seconds_count{method=\"GET\",route=\"/healthz\"} 2",
    ] {
        assert!(text.lines().any(|l| l == line), "no {line:?} in:\n{text}");
    }
}

#[test]
fn series_labels_skip_names_the_config_would_reject() {
    // A monitor that bypassed config validation (as a UI monitor might).
    let mut m = monitor("m", &[], Check::Tcp(TcpCheck { host: "h".to_owned(), port: 1 }));
    m.labels = Labels::from([
        ("kind".to_owned(), "x".to_owned()),
        ("state".to_owned(), "x".to_owned()),
        ("__meta".to_owned(), "x".to_owned()),
        ("a-b".to_owned(), "1".to_owned()),
        ("a.b".to_owned(), "2".to_owned()),
        ("9z".to_owned(), "3".to_owned()),
    ]);
    let labels = series_labels(&m);
    let names: Vec<&str> = labels.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["monitor", "kind", "_9z", "a_b"]);
    assert_eq!(labels[1].1, "tcp");
    assert_eq!(labels[3].1, "1");
}

/// `GET uri` with `authorization` as the `Authorization` header, if any.
async fn get_with(state: crate::AppState, uri: &str, authorization: Option<&str>) -> StatusCode {
    let mut request = Request::get(uri);
    if let Some(value) = authorization {
        request = request.header(header::AUTHORIZATION, value);
    }
    let response = router(state).oneshot(request.body(Body::empty()).unwrap()).await.unwrap();
    response.status()
}

#[tokio::test]
async fn a_metrics_token_guards_both_endpoints() {
    let (state, _dir) = state().await;
    let state = state.with_metrics_token("s3cret");
    for uri in ["/metrics", "/metrics/monitors"] {
        for (authorization, want) in [
            (None, StatusCode::UNAUTHORIZED),
            (Some("Bearer wrong!"), StatusCode::UNAUTHORIZED),
            (Some("Bearer s3cre"), StatusCode::UNAUTHORIZED),
            (Some("Basic s3cret"), StatusCode::UNAUTHORIZED),
            (Some("s3cret"), StatusCode::UNAUTHORIZED),
            (Some("Bearer s3cret"), StatusCode::OK),
            (Some("bearer s3cret"), StatusCode::OK),
        ] {
            assert_eq!(
                get_with(state.clone(), uri, authorization).await,
                want,
                "{uri} {authorization:?}"
            );
        }
    }
}

#[tokio::test]
async fn without_a_token_the_endpoints_are_open() {
    let (state, _dir) = state().await;
    assert_eq!(get_with(state.clone(), "/metrics", None).await, StatusCode::OK);
    assert_eq!(get_with(state, "/metrics/monitors", Some("Bearer any")).await, StatusCode::OK);
}

#[tokio::test]
async fn an_api_token_with_the_metrics_scope_guards_both_endpoints() {
    let (state, _dir) = state().await;
    let (read, _) = issue(&state.store, "ci", &[Scope::Read]).await;
    // A token without the metrics scope leaves the endpoints open.
    assert_eq!(get_with(state.clone(), "/metrics", None).await, StatusCode::OK);
    let (scrape, id) = issue(&state.store, "prom", &[Scope::Metrics]).await;
    let scrape = format!("Bearer {scrape}");
    let read = format!("Bearer {read}");
    for uri in ["/metrics", "/metrics/monitors"] {
        for (authorization, want) in [
            (None, StatusCode::UNAUTHORIZED),
            (Some("Bearer wrong!"), StatusCode::UNAUTHORIZED),
            (Some(read.as_str()), StatusCode::FORBIDDEN),
            (Some(scrape.as_str()), StatusCode::OK),
        ] {
            assert_eq!(
                get_with(state.clone(), uri, authorization).await,
                want,
                "{uri} {authorization:?}"
            );
        }
    }
    assert!(state.store.tokens().await.unwrap().iter().any(|t| t.last_used_at.is_some()));
    // Revoking the last metrics token opens them again.
    state.store.delete_token(id).await.unwrap();
    assert_eq!(get_with(state, "/metrics", None).await, StatusCode::OK);
}

#[tokio::test]
async fn the_metrics_token_and_api_tokens_both_pass() {
    let (state, _dir) = state().await;
    let (scrape, _) = issue(&state.store, "prom", &[Scope::Metrics]).await;
    let state = state.with_metrics_token("s3cret");
    let scrape = format!("Bearer {scrape}");
    for (authorization, want) in [
        (None, StatusCode::UNAUTHORIZED),
        (Some("Bearer s3cret"), StatusCode::OK),
        (Some(scrape.as_str()), StatusCode::OK),
    ] {
        assert_eq!(
            get_with(state.clone(), "/metrics", authorization).await,
            want,
            "{authorization:?}"
        );
    }
}

#[test]
fn the_health_states_are_one_per_variant() {
    let states: Vec<_> = states().collect();
    assert_eq!(states, ["up", "pending", "down", "maintenance", "paused"]);
    // Adding a `Health` variant breaks this match until it is given a
    // position, and `HEALTHS` must hold it there for this to pass.
    let position = |health: Health| match health {
        Health::Up => 0,
        Health::Pending { .. } => 1,
        Health::Down => 2,
        Health::Maintenance => 3,
        Health::Paused => 4,
    };
    let positions: Vec<usize> = HEALTHS.into_iter().map(position).collect();
    assert_eq!(positions, (0..HEALTHS.len()).collect::<Vec<_>>());
}

#[test]
fn an_encoding_failure_is_logged() {
    let (_guard, logs) = capture_logs();
    let response = exposition(Err(std::fmt::Error));
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert!(logs.text().contains("cannot encode the metrics"), "{}", logs.text());
}

#[tokio::test]
async fn a_store_failure_during_a_scrape_is_logged() {
    let (state, _dir) = state().await;
    let state = state.with_metrics_token("s3cret");
    state.store.close().await;
    let (_guard, logs) = capture_logs();
    let status = get_with(state, "/metrics/monitors", Some("Bearer s3cret")).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    let logs = logs.text();
    assert!(logs.contains("cannot read the monitors for a scrape"), "{logs}");
}
