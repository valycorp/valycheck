use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use futures_util::StreamExt;
use serde::Deserialize;
use tempfile::TempDir;
use tower::ServiceExt;
use valycheck_core::Labels;
use valycheck_notify::{Alerting, NamedReceiver};
use valycheck_store::StoredAlert;

use super::*;
use crate::test_support::{monitor, state};

/// An upper bound for waiting on the stream, never a delay.
const PATIENCE: Duration = Duration::from_secs(10);

fn at(secs: i64) -> Timestamp {
    Timestamp::from_second(secs.checked_add(1_800_000_000).unwrap()).unwrap()
}

fn alert(monitor: &str, fingerprint: u64, started: i64, ended: Option<i64>) -> StoredAlert {
    StoredAlert {
        monitor: MonitorId::new(monitor),
        fingerprint,
        labels: Labels::from([
            ("alertname".to_owned(), "MonitorDown".to_owned()),
            ("monitor".to_owned(), monitor.to_owned()),
            ("team".to_owned(), "core".to_owned()),
        ]),
        annotations: BTreeMap::from([("summary".to_owned(), format!("{monitor} is <down>"))]),
        started_at: at(started),
        ended_at: ended.map(at),
    }
}

fn receivers() -> BTreeMap<String, Receiver> {
    #[derive(Deserialize)]
    struct File {
        receiver: Vec<NamedReceiver>,
    }
    let file: File = toml::from_str(
        r#"
[[receiver]]
name = "oncall mail"
email = { to = ["ops@example.com"] }

[[receiver]]
name = "hook"
webhook = { url = "https://user:secret@hooks.example.com:8443/T0KEN?key=s3cret" }
"#,
    )
    .unwrap();
    Alerting::new(file.receiver, Vec::new()).unwrap().receivers().clone()
}

/// A test sender that records what it was asked and answers `result`.
#[derive(Debug)]
struct FakeSender {
    result: Result<(), String>,
    asked: Mutex<Vec<String>>,
}

impl FakeSender {
    fn new(result: Result<(), String>) -> Arc<Self> {
        Arc::new(Self { result, asked: Mutex::default() })
    }
}

impl TestSender for FakeSender {
    fn send_test<'a>(&'a self, receiver: &'a str) -> TestFuture<'a> {
        self.asked.lock().unwrap().push(receiver.to_owned());
        let result = self.result.clone().map_err(Into::into);
        Box::pin(async move { result })
    }
}

async fn app_state() -> (AppState, TempDir) {
    let (state, dir) = state().await;
    for name in ["api", "db"] {
        state.store.insert_monitor(&monitor(name)).await.unwrap();
    }
    (state.with_receivers(&receivers()), dir)
}

async fn body(response: axum::response::Response) -> String {
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    String::from_utf8(body.to_vec()).unwrap()
}

async fn get(state: AppState, uri: &str) -> (StatusCode, String) {
    let request = Request::get(uri).body(Body::empty()).unwrap();
    let response = routes().with_state(state).oneshot(request).await.unwrap();
    (response.status(), body(response).await)
}

async fn test_send(state: AppState, receiver: &str) -> (StatusCode, String) {
    let form = format!("receiver={}", receiver.replace(' ', "+"));
    let request = Request::post("/receivers/test")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header("HX-Request", "true")
        .body(Body::from(form))
        .unwrap();
    let response = routes().with_state(state).oneshot(request).await.unwrap();
    (response.status(), body(response).await)
}

/// The text of the page's section `id`, up to the next section.
fn section<'a>(html: &'a str, id: &str) -> &'a str {
    let needle = format!(r#"id="alerts-{id}""#);
    html.split("<section")
        .find(|s| s.contains(&needle))
        .unwrap_or_else(|| panic!("no {id}: {html}"))
}

#[test]
fn receiver_urls_lose_credentials_path_and_query() {
    let shown = ReceiverInfo::all(&receivers());
    assert_eq!(
        shown,
        [
            ReceiverInfo {
                name: "hook".into(),
                kind: "webhook",
                target: "https://hooks.example.com:8443".into()
            },
            ReceiverInfo {
                name: "oncall mail".into(),
                kind: "email",
                target: "ops@example.com".into()
            },
        ]
    );
}

#[tokio::test]
async fn alerts_page_lists_firing_resolved_and_history() {
    let (state, _dir) = app_state().await;
    state.store.save_alert(&alert("db", 1, 0, Some(90))).await.unwrap();
    state.store.save_alert(&alert("api", 2, 100, None)).await.unwrap();

    let (status, html) = get(state, "/alerts").await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains(r#"hx-ext="sse" sse-connect="/alerts/events""#), "{html}");

    let firing = section(&html, "firing");
    assert!(firing.contains(r#"sse-swap="firing""#), "{firing}");
    assert!(firing.contains("Firing (1)"), "{firing}");
    assert!(firing.contains(r#"<a href="/monitors/api">api</a>"#), "{firing}");
    assert!(firing.contains("api is &lt;down&gt;"), "escaped summary: {firing}");
    assert!(
        firing.contains(r#"<span class="badge" data-variant="outline">team=core</span>"#),
        "{firing}"
    );
    assert!(!firing.contains("alertname="), "alertname is not repeated: {firing}");
    assert!(!firing.contains(">db<"), "{firing}");

    let resolved = section(&html, "resolved");
    assert!(resolved.contains("Resolved (1)") && resolved.contains(">db<"), "{resolved}");
    assert!(resolved.contains("1m 30s"), "duration: {resolved}");
    assert!(!resolved.contains(">api<"), "{resolved}");

    let history = section(&html, "history");
    assert!(history.contains("History (2)"), "{history}");
    assert!(history.find(">api<") < history.find(">db<"), "latest started first: {history}");
}

#[tokio::test]
async fn an_empty_alerts_page_says_so() {
    let (state, _dir) = app_state().await;
    let (status, html) = get(state, "/alerts").await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains("No alerts are firing."), "{html}");
    assert!(html.contains("No alerts yet."), "{html}");
}

#[tokio::test]
async fn receivers_page_lists_receivers_without_secrets_and_their_history() {
    let (state, _dir) = app_state().await;
    let send = |error: Option<&str>| SendRecord {
        receiver: "hook".into(),
        group_key: "0:{monitor=\"api\"}".into(),
        at: at(10),
        firing: vec![2],
        resolved: Vec::new(),
        error: error.map(str::to_owned),
    };
    state.store.record_send(&send(None)).await.unwrap();
    state.store.record_send(&send(Some("HTTP 500"))).await.unwrap();

    let (status, html) = get(state, "/receivers").await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains("<h2>hook</h2>") && html.contains("<h2>oncall mail</h2>"), "{html}");
    assert!(html.contains("https://hooks.example.com:8443"), "{html}");
    for secret in ["secret", "T0KEN", "s3cret"] {
        assert!(!html.contains(secret), "{secret} leaked: {html}");
    }
    assert!(
        html.contains(r#"<input type="hidden" name="receiver" value="oncall mail">"#),
        "{html}"
    );
    assert!(html.contains("1 firing, 0 resolved"), "{html}");
    assert!(html.contains("HTTP 500"), "{html}");
    assert!(html.find("badge-down") < html.find("badge-up"), "latest send first: {html}");
    assert!(html.contains("Nothing sent yet."), "the mail receiver has no sends: {html}");
}

#[tokio::test]
async fn a_test_send_goes_through_the_sender_and_is_logged() {
    let (state, _dir) = app_state().await;
    let sender = FakeSender::new(Ok(()));
    let state = state.with_test_sender(sender.clone());
    let store = state.store.clone();

    let (status, html) = test_send(state, "oncall mail").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(*sender.asked.lock().unwrap(), ["oncall mail"]);
    assert!(html.starts_with(r#"<section class="card receiver">"#), "a card fragment: {html}");
    assert!(html.contains("Test notification sent."), "{html}");
    assert!(html.contains("<td>Test</td>"), "the card's history has it: {html}");

    let log = store.sends_to("oncall mail", 10).await.unwrap();
    assert_eq!(log.len(), 1);
    assert_eq!((log[0].group_key.as_str(), log[0].error.as_deref()), (TEST_GROUP_KEY, None));
    assert_eq!(store.last_sends().await.unwrap(), [], "a test is no group's last send");
}

#[tokio::test]
async fn a_failed_test_send_shows_and_logs_its_error() {
    let (state, _dir) = app_state().await;
    let state = state.with_test_sender(FakeSender::new(Err("connection <refused>".into())));
    let store = state.store.clone();

    let (status, html) = test_send(state, "hook").await;
    assert_eq!(status, StatusCode::OK, "htmx swaps only 2xx answers");
    assert!(html.contains("Test notification failed: connection &lt;refused&gt;"), "{html}");
    let log = store.sends_to("hook", 10).await.unwrap();
    assert_eq!(log[0].error.as_deref(), Some("connection <refused>"));
}

#[tokio::test]
async fn a_test_send_without_a_sender_or_to_an_unknown_receiver_sends_nothing() {
    let (state, _dir) = app_state().await;
    let store = state.store.clone();
    let (status, html) = test_send(state.clone(), "hook").await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains("Test notifications are not available."), "{html}");
    assert_eq!(store.sends_to("hook", 10).await.unwrap(), []);

    let sender = FakeSender::new(Ok(()));
    let (status, _) = test_send(state.with_test_sender(sender.clone()), "nobody").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(sender.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn the_stream_pushes_each_new_alert() {
    let (state, _dir) = app_state().await;
    let (changes, _) = broadcast::channel(16);
    let state = state.with_alert_events(changes.clone());
    let store = state.store.clone();

    let request = Request::get(EVENTS_URL).body(Body::empty()).unwrap();
    let response = routes().with_state(state).oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "text/event-stream");
    let mut body = response.into_body().into_data_stream();
    let mut seen = String::new();
    let mut until = async |needles: &[&str], seen: &mut String| {
        let read = async {
            while !needles.iter().all(|n| seen.contains(n)) {
                let chunk = body.next().await.expect("stream ended").unwrap();
                seen.push_str(std::str::from_utf8(&chunk).unwrap());
            }
        };
        assert!(tokio::time::timeout(PATIENCE, read).await.is_ok(), "no {needles:?} in {seen}");
    };

    // The dispatcher stores the alert, then says so.
    store.save_alert(&alert("api", 2, 100, None)).await.unwrap();
    changes.send(AlertChanged { monitor: MonitorId::new("api") }).unwrap();
    until(&["event: firing\n", "event: resolved\n", "event: history\n"], &mut seen).await;
    let firing = seen.split("event: ").find(|e| e.starts_with("firing")).unwrap();
    assert!(firing.contains("Firing (1)") && firing.contains(">api<"), "{firing}");

    seen.clear();
    store.save_alert(&alert("api", 2, 100, Some(160))).await.unwrap();
    changes.send(AlertChanged { monitor: MonitorId::new("api") }).unwrap();
    until(&["event: history\n"], &mut seen).await;
    assert!(seen.contains("Firing (0)") && seen.contains("Resolved (1)"), "{seen}");
}
