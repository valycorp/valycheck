//! Handler tests for "Sign in with Google", against a fake token endpoint.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::routing::post;
use axum::{Form, Router};
use data_encoding::BASE64URL_NOPAD;
use percent_encoding::percent_decode_str;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::net::TcpListener;

use super::{App, PASSWORD, body, location};
use crate::BaseUrl;
use crate::auth::AuthConfig;
use crate::auth::google::{CALLBACK_PATH, Claims, GoogleLogin, START_PATH};
use crate::auth::limiter::MAX_FAILURES;
use crate::auth::second_factor::unix_seconds;

const CLIENT_ID: &str = "client.apps.googleusercontent.com";
const SECRET: &str = "client-secret";
const ALLOWED: &str = "admin@example.com";
const BASE: &str = "https://valycheck.test";

/// The token endpoint: answers with an ID token over `claims`, keeping the form it got.
#[derive(Clone, Default)]
struct Fake {
    claims: Arc<Mutex<Value>>,
    received: Arc<Mutex<Option<HashMap<String, String>>>>,
}

async fn token(
    State(fake): State<Fake>,
    Form(form): Form<HashMap<String, String>>,
) -> ([(header::HeaderName, &'static str); 1], String) {
    let claims = fake.claims.lock().unwrap().clone();
    *fake.received.lock().unwrap() = Some(form);
    let body = json!({ "id_token": id_token(&claims), "access_token": "unused" });
    ([(header::CONTENT_TYPE, "application/json")], body.to_string())
}

fn id_token(claims: &Value) -> String {
    let header = BASE64URL_NOPAD.encode(br#"{"alg":"RS256","typ":"JWT"}"#);
    let payload = BASE64URL_NOPAD.encode(claims.to_string().as_bytes());
    format!("{header}.{payload}.not-checked")
}

fn google(token_url: &str) -> GoogleLogin {
    let base: BaseUrl = BASE.parse().unwrap();
    GoogleLogin::new(CLIENT_ID, SECRET, &[ALLOWED.to_owned()], &base)
        .unwrap()
        .with_token_url(token_url)
}

async fn google_app() -> (App, Fake) {
    let fake = Fake::default();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/token", listener.local_addr().unwrap());
    let endpoint = Router::new().route("/token", post(token)).with_state(fake.clone());
    tokio::spawn(async move { axum::serve(listener, endpoint).await.unwrap() });
    let app =
        App::build(AuthConfig::default(), |state| state.with_google_login(google(&url))).await;
    (App::with_admin_in(app).await, fake)
}

/// An edit to valid claims that should get them refused.
type Change = fn(&mut Value);

fn valid_claims(nonce: &str) -> Value {
    json!({
        "iss": "https://accounts.google.com",
        "aud": CLIENT_ID,
        "exp": unix_seconds(SystemTime::now()).saturating_add(300),
        "nonce": nonce,
        "sub": "1234567890",
        "email": "Admin@Example.com",
        "email_verified": true,
    })
}

/// What `/login/google` handed the browser: the flow cookie and the query sent to Google.
struct Started {
    cookie: String,
    set_cookie: String,
    query: HashMap<String, String>,
}

impl Started {
    fn param(&self, key: &str) -> &str {
        &self.query[key]
    }
}

async fn start(app: &App) -> Started {
    let response = app.get(START_PATH, None).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    let (url, query) = location(&response).split_once('?').unwrap();
    assert_eq!(url, "https://accounts.google.com/o/oauth2/v2/auth");
    let query = query
        .split('&')
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap();
            (key.to_owned(), percent_decode_str(value).decode_utf8().unwrap().into_owned())
        })
        .collect();
    let set_cookie = cookie_named(response.headers(), "valycheck_google").unwrap();
    let cookie = set_cookie.split(';').next().unwrap().to_owned();
    Started { cookie, set_cookie, query }
}

async fn callback(app: &App, started: &Started, query: &str) -> axum::response::Response {
    app.get(&format!("{CALLBACK_PATH}?{query}"), Some(&started.cookie)).await
}

async fn sign_in(
    app: &App,
    fake: &Fake,
    claims: impl FnOnce(&mut Value),
) -> axum::response::Response {
    let started = start(app).await;
    let mut value = valid_claims(started.param("nonce"));
    claims(&mut value);
    *fake.claims.lock().unwrap() = value;
    callback(app, &started, &format!("code=the-code&state={}", started.param("state"))).await
}

fn cookie_named(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|value| value.to_str().unwrap())
        .find(|cookie| cookie.starts_with(&format!("{name}=")))
        .map(str::to_owned)
}

fn session(headers: &HeaderMap) -> Option<String> {
    cookie_named(headers, "valycheck_session")
        .map(|cookie| cookie.split(';').next().unwrap().to_owned())
}

#[tokio::test]
async fn start_sends_the_browser_to_google_with_a_pkce_challenge() {
    let (app, _) = google_app().await;
    let started = start(&app).await;
    assert_eq!(started.param("client_id"), CLIENT_ID);
    assert_eq!(started.param("redirect_uri"), "https://valycheck.test/login/google/callback");
    assert_eq!(started.param("response_type"), "code");
    assert_eq!(started.param("scope"), "openid email");
    assert_eq!(started.param("code_challenge_method"), "S256");
    for key in ["state", "nonce", "code_challenge"] {
        assert_eq!(started.param(key).len(), 43, "{key}");
    }
    for attribute in ["HttpOnly", "SameSite=Lax", "Secure", "Path=/login/google", "Max-Age=600"] {
        assert!(started.set_cookie.contains(attribute), "{}", started.set_cookie);
    }
    let again = start(&app).await;
    assert_ne!(again.param("state"), started.param("state"));
}

#[tokio::test]
async fn an_allowed_verified_account_signs_the_admin_in() {
    let (app, fake) = google_app().await;
    let started = start(&app).await;
    *fake.claims.lock().unwrap() = valid_claims(started.param("nonce"));
    let response =
        callback(&app, &started, &format!("code=the-code&state={}", started.param("state"))).await;
    assert_eq!(response.status(), StatusCode::OK);
    let cleared = cookie_named(response.headers(), "valycheck_google").unwrap();
    assert!(cleared.contains("Max-Age=0"), "{cleared}");
    let cookie = session(response.headers()).unwrap();
    assert!(body(response).await.contains(r#"content="0;url=/""#));

    let sent = fake.received.lock().unwrap().clone().unwrap();
    assert_eq!(sent["grant_type"], "authorization_code");
    assert_eq!(sent["code"], "the-code");
    assert_eq!(sent["client_id"], CLIENT_ID);
    assert_eq!(sent["client_secret"], SECRET);
    assert_eq!(sent["redirect_uri"], "https://valycheck.test/login/google/callback");
    let challenge = BASE64URL_NOPAD.encode(&Sha256::digest(sent["code_verifier"].as_bytes()));
    assert_eq!(challenge, started.param("code_challenge"));

    assert_eq!(app.get("/", Some(&cookie)).await.status(), StatusCode::OK);
}

#[tokio::test]
async fn claims_that_do_not_check_out_sign_nobody_in() {
    let cases: [(&str, Change); 7] = [
        ("an email not on the list", |c| c["email"] = json!("someone@example.com")),
        ("an unverified email", |c| c["email_verified"] = json!(false)),
        ("no email", |c| drop(c.as_object_mut().unwrap().remove("email"))),
        ("another client's token", |c| c["aud"] = json!("other.apps.googleusercontent.com")),
        ("another issuer", |c| c["iss"] = json!("https://accounts.example.com")),
        ("an expired token", |c| {
            c["exp"] = json!(unix_seconds(SystemTime::now()).saturating_sub(1));
        }),
        ("another attempt's nonce", |c| c["nonce"] = json!("not-the-nonce")),
    ];
    for (case, change) in cases {
        let (app, fake) = google_app().await;
        let response = sign_in(&app, &fake, change).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{case}");
        assert_eq!(session(response.headers()), None, "{case}");
        assert!(body(response).await.contains("may not sign in here"), "{case}");
    }
}

#[tokio::test]
async fn an_unreadable_id_token_is_a_bad_gateway() {
    let (app, fake) = google_app().await;
    let response = sign_in(&app, &fake, |claims| *claims = json!("not an object")).await;
    assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
    assert_eq!(session(response.headers()), None);
}

#[tokio::test]
async fn a_callback_from_another_attempt_never_reaches_google() {
    let (app, fake) = google_app().await;
    let started = start(&app).await;
    *fake.claims.lock().unwrap() = valid_claims(started.param("nonce"));
    let other = start(&app).await;
    for (cookie, query) in [
        (Some(started.cookie.as_str()), format!("code=c&state={}", other.param("state"))),
        (Some(started.cookie.as_str()), "code=c".to_owned()),
        (None, format!("code=c&state={}", started.param("state"))),
        (
            Some(started.cookie.as_str()),
            format!("error=access_denied&state={}", started.param("state")),
        ),
    ] {
        let response = app.get(&format!("{CALLBACK_PATH}?{query}"), cookie).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{query}");
        assert_eq!(session(response.headers()), None, "{query}");
    }
    assert!(fake.received.lock().unwrap().is_none());
}

#[tokio::test]
async fn repeated_failures_stop_reaching_google_but_leave_the_password_usable() {
    let (app, fake) = google_app().await;
    let unlisted: Change = |claims| claims["email"] = json!("someone@example.com");
    for _ in 1..MAX_FAILURES {
        assert_eq!(sign_in(&app, &fake, unlisted).await.status(), StatusCode::FORBIDDEN);
    }
    assert_eq!(sign_in(&app, &fake, |_| {}).await.status(), StatusCode::OK);
    for _ in 0..MAX_FAILURES {
        assert_eq!(sign_in(&app, &fake, unlisted).await.status(), StatusCode::FORBIDDEN);
    }

    *fake.received.lock().unwrap() = None;
    let response = sign_in(&app, &fake, |_| {}).await;
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(response.headers().contains_key(header::RETRY_AFTER));
    assert_eq!(session(response.headers()), None);
    assert!(fake.received.lock().unwrap().is_none());
    assert_eq!(app.login(PASSWORD).await.status(), StatusCode::SEE_OTHER);
}

#[tokio::test]
async fn with_totp_on_google_sign_in_still_asks_for_the_code() {
    let (app, fake) = google_app().await;
    assert!(app.store.enable_totp(b"12345678901234567890", 0, &[]).await.unwrap());
    let response = sign_in(&app, &fake, |_| {}).await;
    assert_eq!(response.status(), StatusCode::OK);
    let cookie = session(response.headers()).unwrap();
    assert!(body(response).await.contains(r#"content="0;url=/login/code""#));
    assert_eq!(app.get("/", Some(&cookie)).await.status(), StatusCode::SEE_OTHER);
    assert_eq!(app.get("/login/code", Some(&cookie)).await.status(), StatusCode::OK);
}

#[tokio::test]
async fn before_setup_google_sign_in_goes_to_setup() {
    let app = App::build(AuthConfig::default(), |state| {
        state.with_google_login(google("http://127.0.0.1:9/token"))
    })
    .await;
    let response = app.get(START_PATH, None).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(location(&response), "/setup");
}

#[tokio::test]
async fn without_google_its_routes_are_not_found_and_the_login_page_omits_it() {
    let app = App::with_admin(AuthConfig::default()).await;
    assert_eq!(app.get(START_PATH, None).await.status(), StatusCode::NOT_FOUND);
    assert_eq!(app.get(CALLBACK_PATH, None).await.status(), StatusCode::NOT_FOUND);
    assert!(!body(app.get("/login", None).await).await.contains(START_PATH));
    let (app, _) = google_app().await;
    let page = body(app.get("/login", None).await).await;
    assert!(page.contains(r#"href="https://valycheck.test/login/google""#), "{page}");
}

#[test]
fn the_id_token_payload_is_read_without_its_signature() {
    let token = id_token(&valid_claims("n"));
    let claims = Claims::from_id_token(&token).unwrap();
    let now = SystemTime::now();
    assert_eq!(google("http://unused").admit(&claims, "n", now), Ok("Admin@Example.com"));
    assert!(Claims::from_id_token("only-one-part").is_none());
    assert!(Claims::from_id_token("a.!!!.c").is_none());
}

#[test]
fn a_google_login_needs_a_client_and_an_allowed_email() {
    use crate::auth::InvalidGoogleLogin;
    let base: BaseUrl = BASE.parse().unwrap();
    let allowed = [ALLOWED.to_owned()];
    assert_eq!(
        GoogleLogin::new(" ", SECRET, &allowed, &base).unwrap_err(),
        InvalidGoogleLogin::NoClientId
    );
    assert_eq!(
        GoogleLogin::new(CLIENT_ID, "", &allowed, &base).unwrap_err(),
        InvalidGoogleLogin::NoClientSecret
    );
    assert_eq!(
        GoogleLogin::new(CLIENT_ID, SECRET, &[], &base).unwrap_err(),
        InvalidGoogleLogin::NoAllowedEmails
    );
    assert_eq!(
        GoogleLogin::new(CLIENT_ID, SECRET, &["admin".to_owned()], &base).unwrap_err(),
        InvalidGoogleLogin::InvalidEmail("admin".to_owned()),
    );
    let debug = format!("{:?}", GoogleLogin::new(CLIENT_ID, SECRET, &allowed, &base).unwrap());
    assert!(!debug.contains(SECRET), "{debug}");
}
