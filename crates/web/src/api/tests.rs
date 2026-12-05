use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use jiff::Timestamp;
use serde_json::{Value, json};
use tower::ServiceExt;
use valycheck_core::{Beat, Check, Health, Labels, Monitor, Outcome, Verdict};
use valycheck_store::{Scope, StoredAlert};

use crate::test_support::{monitor, state};
use crate::tokens::issue;
use crate::{AppState, router};

/// `GET uri` through the whole router, with `token` as a bearer token: the
/// status, the `WWW-Authenticate` header and the body as JSON.
async fn get(
    state: &AppState,
    uri: &str,
    token: Option<&str>,
) -> (StatusCode, Option<String>, Value) {
    let mut request = Request::get(uri);
    if let Some(token) = token {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let response =
        router(state.clone()).oneshot(request.body(Body::empty()).unwrap()).await.unwrap();
    let status = response.status();
    let challenge = response
        .headers()
        .get(header::WWW_AUTHENTICATE)
        .map(|value| value.to_str().unwrap().to_owned());
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json", "{uri}");
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, challenge, serde_json::from_slice(&body).unwrap())
}

/// `method uri` through the whole router with `token`: the status, the
/// `Allow` header and the body as text.
async fn call(
    state: &AppState,
    method: &str,
    uri: &str,
    token: Option<&str>,
) -> (StatusCode, Option<String>, String) {
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let response =
        router(state.clone()).oneshot(request.body(Body::empty()).unwrap()).await.unwrap();
    let status = response.status();
    let allow = response.headers().get(header::ALLOW).map(|v| v.to_str().unwrap().to_owned());
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, allow, String::from_utf8(body.to_vec()).unwrap())
}

/// An HTTP monitor whose URL holds a password.
fn secret_monitor() -> Monitor {
    let check: Check = serde_json::from_value(
        json!({ "http": { "url": "https://user:hunter2@api.example.com/health" } }),
    )
    .unwrap();
    let mut parts = monitor("api").into_parts();
    parts.labels = Labels::from([("team".to_owned(), "core".to_owned())]);
    parts.check = check;
    Monitor::new(parts).unwrap()
}

#[tokio::test]
async fn every_endpoint_needs_a_token_with_the_read_scope() {
    let (state, _dir) = state().await;
    let (read, _) = issue(&state.store, "ci", &[Scope::Read]).await;
    let (metrics, _) = issue(&state.store, "prom", &[Scope::Metrics]).await;
    let unknown = format!("vct_{}", "0".repeat(64));
    for uri in ["/api/v1/monitors", "/api/v1/alerts"] {
        for token in [None, Some("garbage"), Some(unknown.as_str())] {
            let (status, challenge, body) = get(&state, uri, token).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri} {token:?}");
            assert_eq!(challenge.as_deref(), Some("Bearer realm=\"valycheck\""), "{uri}");
            assert!(body["error"].as_str().unwrap().contains("API token"), "{body}");
        }
        let (status, challenge, body) = get(&state, uri, Some(&metrics)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{uri}");
        assert!(challenge.unwrap().contains("error=\"insufficient_scope\""));
        assert!(body["error"].as_str().unwrap().contains("read scope"), "{body}");

        assert_eq!(get(&state, uri, Some(&read)).await.0, StatusCode::OK, "{uri}");
    }
}

#[tokio::test]
async fn a_session_alone_does_not_open_the_api() {
    // Without a token the API answers 401 JSON, not the login redirect.
    let (state, _dir) = state().await;
    assert_eq!(get(&state, "/api/v1/monitors/x", None).await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn an_unknown_api_path_is_a_json_404_after_the_token_check() {
    let (state, _dir) = state().await;
    let (read, _) = issue(&state.store, "ci", &[Scope::Read]).await;
    for uri in ["/api/does-not-exist", "/api/v1/nope", "/api/v1/monitors/x/y"] {
        // Without a token, unknown and known paths look the same.
        let (status, _, body) = get(&state, uri, None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
        assert!(body["error"].as_str().unwrap().contains("API token"), "{body}");

        let (status, _, body) = get(&state, uri, Some(&read)).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
        assert_eq!(body, json!({ "error": "no such API endpoint" }));
    }
}

#[tokio::test]
async fn a_wrong_method_is_a_json_405_after_the_token_check() {
    let (state, _dir) = state().await;
    let (read, _) = issue(&state.store, "ci", &[Scope::Read]).await;
    let (status, _, _) = call(&state, "POST", "/api/v1/monitors", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, allow, body) = call(&state, "DELETE", "/api/v1/monitors/x", Some(&read)).await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    assert!(allow.unwrap().contains("GET"));
    let body: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(body, json!({ "error": "the endpoint does not allow this method" }));
}

/// What the monitors test expects: `api` down since a beat at `at`, and
/// `fresh` never checked.
fn expected_monitors(at: Timestamp) -> Value {
    json!({ "monitors": [
        {
            "id": "api",
            "name": "api",
            "kind": "http",
            "source": "ui",
            "interval": "30s",
            "labels": { "team": "core" },
            "health": "down",
            "last_beat": {
                "at": at.to_string(),
                "up": false,
                "reason": "status 503 not in 2xx",
                "latency_ms": 42.5,
                "cert_expires_at": null,
            },
            "uptime_24h": 0.0,
        },
        {
            "id": "fresh",
            "name": "fresh",
            "kind": "tcp",
            "source": "ui",
            "interval": "30s",
            "labels": {},
            "health": null,
            "last_beat": null,
            "uptime_24h": null,
        },
    ] })
}

#[tokio::test]
async fn monitors_show_health_labels_kind_last_beat_and_uptime_but_no_secret() {
    let (state, _dir) = state().await;
    let store = &state.store;
    let (read, _) = issue(store, "ci", &[Scope::Read]).await;
    let api = secret_monitor();
    store.insert_monitor(&api).await.unwrap();
    store.insert_monitor(&monitor("fresh")).await.unwrap();
    let now = Timestamp::now();
    // Whole seconds: the store keeps microseconds.
    let at = Timestamp::from_second(now.as_second().saturating_sub(600)).unwrap();
    let beat = Beat {
        monitor: api.id.clone(),
        at,
        outcome: Outcome {
            verdict: Verdict::Down { reason: "status 503 not in 2xx".to_owned() },
            latency: Some(Duration::from_micros(42_500)),
            cert_expires_at: None,
        },
        health: Health::Down,
    };
    store.append_beat(&beat).await.unwrap();
    store.set_state(&api.id, Health::Down).await.unwrap();
    store.roll_up(now).await.unwrap();

    let (status, _, body) = get(&state, "/api/v1/monitors", Some(&read)).await;
    assert_eq!(status, StatusCode::OK);
    let text = body.to_string();
    assert!(!text.contains("hunter2") && !text.contains("example.com"), "{text}");
    assert_eq!(body, expected_monitors(at));

    let (status, _, one) = get(&state, "/api/v1/monitors/api", Some(&read)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(one, body["monitors"][0]);
    let (status, _, missing) = get(&state, "/api/v1/monitors/nope", Some(&read)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(missing, json!({ "error": "no such monitor" }));
}

#[tokio::test]
async fn alerts_list_the_firing_ones() {
    let (state, _dir) = state().await;
    let store = &state.store;
    let (read, _) = issue(store, "ci", &[Scope::Read]).await;
    let api = monitor("api");
    store.insert_monitor(&api).await.unwrap();
    let started = Timestamp::from_second(1_800_000_000).unwrap();
    let alert = |fingerprint: u64, ended_at| StoredAlert {
        monitor: api.id.clone(),
        fingerprint,
        labels: Labels::from([("alertname".to_owned(), "MonitorDown".to_owned())]),
        annotations: [("summary".to_owned(), "api is down".to_owned())].into(),
        started_at: started,
        ended_at,
    };
    let ended = started.checked_add(jiff::SignedDuration::from_hours(1)).unwrap();
    store.save_alert(&alert(1, Some(ended))).await.unwrap();
    store.save_alert(&alert(0xabc, None)).await.unwrap();

    let (status, _, body) = get(&state, "/api/v1/alerts", Some(&read)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({ "alerts": [{
            "monitor": "api",
            "fingerprint": "0000000000000abc",
            "state": "firing",
            "labels": { "alertname": "MonitorDown" },
            "annotations": { "summary": "api is down" },
            "started_at": "2027-01-15T08:00:00Z",
            "ended_at": null,
        }] })
    );
}

#[tokio::test]
async fn a_request_records_the_token_use() {
    let (state, _dir) = state().await;
    let (read, _) = issue(&state.store, "ci", &[Scope::Read]).await;
    assert_eq!(state.store.tokens().await.unwrap()[0].last_used_at, None);
    get(&state, "/api/v1/alerts", Some(&read)).await;
    assert!(state.store.tokens().await.unwrap()[0].last_used_at.is_some());
}
