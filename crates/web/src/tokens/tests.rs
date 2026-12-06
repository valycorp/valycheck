use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode, header};
use axum::response::Response;
use tower::ServiceExt;
use valycheck_store::Scope;

use jiff::Timestamp;
use valycheck_store::Store;

use super::{
    Denied, PREFIX, Plain, TOUCH_INTERVAL_S, authorize, authorize_at, bearer, hash, issue, record,
    routes, well_formed,
};
use crate::test_support::{capture_logs, state};
use crate::{AppState, router};

async fn send(state: &AppState, request: Request<Body>) -> Response {
    routes().with_state(state.clone()).oneshot(request).await.unwrap()
}

async fn post(state: &AppState, uri: &str, form: &str) -> Response {
    let request = Request::post(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(form.to_owned()))
        .unwrap();
    send(state, request).await
}

async fn body(response: Response) -> String {
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// The token a page shows in the clear, if any.
fn shown_token(html: &str) -> Option<&str> {
    let start = html.find(&format!("value=\"{PREFIX}"))?.checked_add("value=\"".len())?;
    html.get(start..start.checked_add(PREFIX.len().checked_add(64)?)?)
}

#[tokio::test]
async fn create_shows_the_token_once_and_stores_only_its_hash() {
    let (state, _dir) = state().await;
    let response =
        post(&state, "/tokens", "name=+prometheus+&scope=metrics&scope=read&scope=read").await;
    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let html = body(response).await;
    let token = shown_token(&html).unwrap_or_else(|| panic!("no token shown: {html}")).to_owned();
    assert!(well_formed(&token), "{token}");
    assert!(html.contains("Copy it now"), "{html}");

    let stored = state.store.tokens().await.unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].name, "prometheus");
    assert_eq!(stored[0].scopes, [Scope::Read, Scope::Metrics]);
    assert_eq!(stored[0].last_used_at, None);
    let found = state.store.token_by_hash(&hash(&token)).await.unwrap().unwrap();
    assert_eq!(found.id, stored[0].id);
    assert_eq!(state.store.token_by_hash(&token).await.unwrap(), None, "not stored in the clear");

    let response = send(&state, Request::get("/tokens").body(Body::empty()).unwrap()).await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body(response).await;
    assert!(html.contains("prometheus") && html.contains("Never"), "{html}");
    assert!(!html.contains(&token) && shown_token(&html).is_none(), "shown only once: {html}");
}

#[tokio::test]
async fn create_refuses_a_bad_form() {
    let (state, _dir) = state().await;
    let long = format!("name={}&scope=read", "x".repeat(65));
    for (form, says) in [
        ("name=&scope=read", "Name the token"),
        ("name=ci", "at least one scope"),
        ("name=ci&scope=admin", "unknown scope"),
        (long.as_str(), "too long"),
    ] {
        let response = post(&state, "/tokens", form).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY, "{form}");
        let html = body(response).await;
        assert!(html.contains(says), "{form}: {html}");
        assert!(shown_token(&html).is_none(), "{form}");
    }
    assert_eq!(state.store.tokens().await.unwrap(), []);
}

#[tokio::test]
async fn revoking_a_token_stops_it_at_once() {
    let (state, _dir) = state().await;
    let (token, id) = issue(&state.store, "ci", &[Scope::Read]).await;
    let (_, kept) = issue(&state.store, "other", &[Scope::Read]).await;
    assert!(authorize(&state.store, Some(&token), Scope::Read).await.is_ok());

    let response = post(&state, &format!("/tokens/{id}/revoke"), "").await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(response.headers()[header::LOCATION], "/tokens");
    assert!(matches!(
        authorize(&state.store, Some(&token), Scope::Read).await,
        Err(Denied::Unauthenticated)
    ));
    let left: Vec<i64> = state.store.tokens().await.unwrap().iter().map(|t| t.id).collect();
    assert_eq!(left, [kept]);

    let again = post(&state, &format!("/tokens/{id}/revoke"), "").await;
    assert_eq!(again.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_page_and_its_actions_need_the_admin() {
    let (state, _dir) = state().await;
    let (_, id) = issue(&state.store, "ci", &[Scope::Read]).await;
    let app = router(state.clone());
    let get = Request::get("/tokens").body(Body::empty()).unwrap();
    let response = app.clone().oneshot(get).await.unwrap();
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(response.headers()[header::LOCATION], "/login");
    for uri in ["/tokens".to_owned(), format!("/tokens/{id}/revoke")] {
        let request = Request::post(uri.as_str())
            .header(header::HOST, "valycheck.test")
            .header(header::ORIGIN, "http://valycheck.test")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from("name=x&scope=read"))
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::SEE_OTHER, "{uri}");
        assert_eq!(response.headers()[header::LOCATION], "/login", "{uri}");
    }
    assert_eq!(state.store.tokens().await.unwrap().len(), 1, "nothing created or revoked");
}

#[tokio::test]
async fn authorize_checks_the_scope_and_records_the_last_use() {
    let (state, _dir) = state().await;
    let store = &state.store;
    let (token, _) = issue(store, "prom", &[Scope::Metrics]).await;
    assert!(matches!(authorize(store, None, Scope::Read).await, Err(Denied::Unauthenticated)));
    let unknown = format!("{PREFIX}{}", "0".repeat(64));
    assert!(matches!(
        authorize(store, Some(&unknown), Scope::Metrics).await,
        Err(Denied::Unauthenticated)
    ));
    assert!(matches!(authorize(store, Some(&token), Scope::Read).await, Err(Denied::Forbidden)));
    assert_eq!(store.tokens().await.unwrap()[0].last_used_at, None, "a refusal is not a use");
    let used = authorize(store, Some(&token), Scope::Metrics).await.unwrap();
    assert_eq!(used.name, "prom");
    assert!(store.tokens().await.unwrap()[0].last_used_at.is_some());
}

/// A time in 2027, `secs` after the epoch second `1_800_000_000`.
fn at(secs: i64) -> Timestamp {
    Timestamp::from_second(secs.checked_add(1_800_000_000).unwrap()).unwrap()
}

async fn last_used(store: &Store, id: i64) -> Option<Timestamp> {
    store.tokens().await.unwrap().iter().find(|t| t.id == id).unwrap().last_used_at
}

#[tokio::test]
async fn the_last_use_is_written_once_a_minute_not_once_a_request() {
    let (state, _dir) = state().await;
    let store = &state.store;
    let (token, id) = issue(store, "ci", &[Scope::Read]).await;

    // Five requests in the first minute: only the first writes the use.
    authorize_at(store, Some(&token), Scope::Read, at(0)).await.unwrap();
    assert_eq!(last_used(store, id).await, Some(at(0)));
    for secs in [1, 20, 59] {
        authorize_at(store, Some(&token), Scope::Read, at(secs)).await.unwrap();
        assert_eq!(last_used(store, id).await, Some(at(0)), "written again at {secs}s");
    }

    // A minute after the recorded use, the next request writes its own.
    authorize_at(store, Some(&token), Scope::Read, at(TOUCH_INTERVAL_S)).await.unwrap();
    assert_eq!(last_used(store, id).await, Some(at(TOUCH_INTERVAL_S)));
    authorize_at(store, Some(&token), Scope::Read, at(TOUCH_INTERVAL_S + 30)).await.unwrap();
    assert_eq!(last_used(store, id).await, Some(at(TOUCH_INTERVAL_S)));
}

#[tokio::test]
async fn a_failed_write_of_the_last_use_is_logged_and_changes_nothing() {
    let (state, _dir) = state().await;
    let (plain, _) = issue(&state.store, "ci", &[Scope::Read]).await;
    let token = state.store.token_by_hash(&hash(&plain)).await.unwrap().unwrap();
    // A store that answers nothing: every query fails.
    let (closed, _closed_dir) = crate::test_support::state().await;
    closed.store.close().await;
    let (_guard, logs) = capture_logs();

    record(&closed.store, &token, at(0)).await;

    let logs = logs.text();
    assert!(
        logs.lines().any(|line| {
            line.contains("WARN") && line.contains("cannot record the last use of an API token")
        }),
        "{logs}"
    );
}

#[test]
fn tokens_are_prefixed_hex_and_hashed_with_sha256() {
    let plain = Plain::generate().unwrap();
    assert!(well_formed(plain.expose()), "{}", plain.expose());
    assert_ne!(plain, Plain::generate().unwrap());
    assert!(!format!("{plain:?}").contains(plain.expose()));
    assert!(!well_formed("vct_abc"));
    assert!(!well_formed(&format!("{PREFIX}{}", "A".repeat(64))));
    assert!(!well_formed(&format!("xyz_{}", "a".repeat(64))));
    assert_eq!(hash("abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
}

#[test]
fn bearer_reads_the_authorization_header() {
    let headers = |value: &str| {
        let mut headers = HeaderMap::new();
        headers.insert(header::AUTHORIZATION, value.parse().unwrap());
        headers
    };
    assert_eq!(bearer(&headers("Bearer abc")), Some("abc"));
    assert_eq!(bearer(&headers("bearer  abc ")), Some("abc"));
    assert_eq!(bearer(&headers("Basic abc")), None);
    assert_eq!(bearer(&headers("abc")), None);
    assert_eq!(bearer(&HeaderMap::new()), None);
}
