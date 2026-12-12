//! Handler tests for the TOTP second factor: enrolment, the login code
//! step, wrong codes, replays, recovery codes and rate limiting.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::http::{StatusCode, header};

use super::{App, PASSWORD, body, form_post, location, refused_after_checking, session_cookie};
use crate::auth::AuthConfig;
use crate::auth::limiter::MAX_FAILURES;
use crate::auth::second_factor::PENDING_SECS;
use crate::auth::totp::{RECOVERY_CODES, Secret, recovery_hash, step_at};

const KEY: &[u8] = b"12345678901234567890";
const RECOVERY: &str = "abcd-efgh-ijkl-mnop";

fn key() -> Secret {
    Secret::from_bytes(KEY.to_vec())
}

fn code(secret: &Secret, step: u64) -> String {
    format!("{:06}", secret.code(step).unwrap())
}

fn now() -> u64 {
    step_at(SystemTime::now())
}

/// A six-digit code no step near now has.
fn wrong_code(secret: &Secret) -> String {
    let now = now();
    let near: Vec<u32> = (now.saturating_sub(3)..=now.saturating_add(3))
        .map(|step| secret.code(step).unwrap())
        .collect();
    let wrong = (0..10).find(|candidate| !near.contains(candidate)).unwrap();
    format!("{wrong:06}")
}

impl App {
    /// An admin with TOTP on (no step used yet) and one recovery code.
    async fn with_totp() -> Self {
        let app = Self::with_admin(AuthConfig::default()).await;
        assert!(app.store.enable_totp(KEY, 0, &[recovery_hash(RECOVERY)]).await.unwrap());
        app
    }

    /// The right password: the session cookie awaiting a code.
    async fn password_step(&self) -> String {
        let response = self.login(PASSWORD).await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(location(&response), "/login/code");
        session_cookie(response.headers())
    }

    async fn submit_code(&self, cookie: &str, code: &str) -> axum::response::Response {
        self.post("/login/code", &format!("code={code}"), Some(cookie)).await
    }
}

#[tokio::test]
async fn a_right_password_then_a_right_code_logs_in() {
    let app = App::with_totp().await;
    let pending = app.password_step().await;
    // The password alone is not a login.
    let response = app.get("/", Some(&pending)).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(location(&response), "/login");
    let page = app.get("/login/code", Some(&pending)).await;
    assert_eq!(page.status(), StatusCode::OK);
    assert!(body(page).await.contains("Two-factor authentication"));

    let response = app.submit_code(&pending, &wrong_code(&key())).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(body(response).await.contains("That code is not right."));

    let response = app.submit_code(&pending, &code(&key(), now())).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(location(&response), "/");
    let cookie = session_cookie(response.headers());
    assert_eq!(app.get("/", Some(&cookie)).await.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_code_is_not_accepted_twice() {
    let app = App::with_totp().await;
    let used = code(&key(), now());
    let pending = app.password_step().await;
    assert_eq!(app.submit_code(&pending, &used).await.status(), StatusCode::SEE_OTHER);

    let pending = app.password_step().await;
    let response = app.submit_code(&pending, &used).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(body(response).await.contains("That code was used already."));
    let response = app.get("/", Some(&pending)).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
}

#[tokio::test]
async fn a_recovery_code_logs_in_once() {
    let app = App::with_totp().await;
    let pending = app.password_step().await;
    let response = app.submit_code(&pending, &RECOVERY.to_uppercase()).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(location(&response), "/");
    assert_eq!(app.store.recovery_codes_left().await.unwrap(), 0);

    let pending = app.password_step().await;
    let response = app.submit_code(&pending, RECOVERY).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn wrong_codes_are_rate_limited_like_passwords() {
    let app = App::with_totp().await;
    let pending = app.password_step().await;
    for _ in 0..MAX_FAILURES {
        let response = app.submit_code(&pending, &wrong_code(&key())).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    let response = app.submit_code(&pending, &code(&key(), now())).await;
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    // The count is the login's: the password is refused too.
    assert_eq!(app.login(PASSWORD).await.status(), StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn concurrent_wrong_codes_reach_verification_at_most_max_failures_times() {
    let app = App::with_totp().await;
    let pending = app.password_step().await;
    let attempts = MAX_FAILURES * 3;
    let form = format!("code={}", wrong_code(&key()));
    let requests = (0..attempts).map(|_| form_post("/login/code", &form, Some(&pending)));
    let statuses = app.send_all(requests).await;
    assert_eq!(statuses.len(), usize::try_from(attempts).unwrap());
    let verified = refused_after_checking(&statuses);
    assert_eq!(verified, usize::try_from(MAX_FAILURES).unwrap(), "{statuses:?}");
}

#[tokio::test]
async fn a_pending_login_expires_at_its_deadline() {
    let app = App::with_totp().await;
    let start = SystemTime::now();
    app.clock.set(start);
    let pending = app.password_step().await;
    let after = |secs: i64| start.checked_add(Duration::from_secs(secs.unsigned_abs())).unwrap();

    app.clock.set(after(PENDING_SECS - 1));
    assert_eq!(app.get("/login/code", Some(&pending)).await.status(), StatusCode::OK);

    app.clock.set(after(PENDING_SECS));
    let response = app.get("/login/code", Some(&pending)).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(location(&response), "/login");
    let right = code(&key(), step_at(after(PENDING_SECS)));
    let response = app.submit_code(&pending, &right).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(location(&response), "/login");
    assert_eq!(app.store.totp().await.unwrap().unwrap().last_step, 0, "the code was not used");
}

#[tokio::test]
async fn a_code_is_checked_against_the_clock_at_a_step_boundary() {
    // The first second of step `STEP`, pinned so the codes never vary.
    const STEP: u64 = 60_000_000;
    let boundary = UNIX_EPOCH.checked_add(Duration::from_secs(STEP * 30)).unwrap();
    let before = boundary.checked_sub(Duration::from_secs(1)).unwrap();
    assert_eq!((step_at(before), step_at(boundary)), (STEP - 1, STEP));
    let app = App::with_totp().await;
    let ahead = code(&key(), STEP + 1);

    // A second before the boundary the code is two steps ahead.
    app.clock.set(before);
    let pending = app.password_step().await;
    let response = app.submit_code(&pending, &ahead).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(body(response).await.contains("That code is not right."));

    // At the boundary it is one step ahead, which is accepted.
    app.clock.set(boundary);
    let response = app.submit_code(&pending, &ahead).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(location(&response), "/");
}

#[tokio::test]
async fn the_code_step_needs_the_password_first() {
    let app = App::with_totp().await;
    let response = app.get("/login/code", None).await;
    assert_eq!(location(&response), "/login");
    let response = app.post("/login/code", &format!("code={}", code(&key(), now())), None).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(location(&response), "/login");
    assert_eq!(app.store.totp().await.unwrap().unwrap().last_step, 0, "the code was not used");
}

/// The value of `secret=` in the page's setup URI.
fn enrolled_key(page: &str) -> Secret {
    let encoded = page.split("secret=").nth(1).unwrap().split('&').next().unwrap();
    Secret::from_base32(encoded).unwrap()
}

fn recovery_codes(page: &str) -> Vec<String> {
    page.split("<code class=\"recovery\">")
        .skip(1)
        .map(|rest| rest.split("</code>").next().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn enrol_confirm_and_disable_from_the_account_page() {
    let app = App::with_admin(AuthConfig::default()).await;
    let cookie = app.session().await;
    let page = body(app.get("/account", Some(&cookie)).await).await;
    assert!(page.contains("Set up two-factor authentication"), "{page}");

    let response = app.post("/account/totp/enrol", "", Some(&cookie)).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(location(&response), "/account");
    let response = app.get("/account", Some(&cookie)).await;
    // The key is on the page, so the browser keeps no copy of it.
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let page = body(response).await;
    assert!(page.contains("otpauth://totp/valycheck:admin?secret="), "{page}");
    assert!(page.contains("<svg"), "{page}");
    let secret = enrolled_key(&page);
    assert!(app.store.totp().await.unwrap().is_none(), "not on before a code confirms it");

    let response = app.post("/account/totp/confirm", "code=12345", Some(&cookie)).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let wrong = format!("code={}", wrong_code(&secret));
    let response = app.post("/account/totp/confirm", &wrong, Some(&cookie)).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert!(app.store.totp().await.unwrap().is_none());

    let right = format!("code={}", code(&secret, now()));
    let response = app.post("/account/totp/confirm", &right, Some(&cookie)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let codes = recovery_codes(&body(response).await);
    assert_eq!(codes.len(), RECOVERY_CODES);
    let stored = app.store.totp().await.unwrap().unwrap();
    assert_eq!(stored.secret.expose(), secret.as_bytes());
    assert_eq!(app.store.recovery_codes_left().await.unwrap(), 10);
    // Still logged in, and the page says it is on.
    let page = body(app.get("/account", Some(&cookie)).await).await;
    assert!(page.contains("10 recovery codes left"), "{page}");

    // The confirming code cannot log in again.
    let response = app.post("/account/totp/disable", &right, Some(&cookie)).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let recovery = format!("code={}", codes.first().unwrap());
    let response = app.post("/account/totp/disable", &recovery, Some(&cookie)).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert!(app.store.totp().await.unwrap().is_none());
    assert_eq!(app.store.recovery_codes_left().await.unwrap(), 0);

    // Off again: the password alone logs in.
    assert_eq!(location(&app.login(PASSWORD).await), "/");
}

#[tokio::test]
async fn regenerating_recovery_codes_replaces_the_old_ones() {
    let app = App::with_totp().await;
    let pending = app.password_step().await;
    let response = app.submit_code(&pending, &code(&key(), now())).await;
    assert_eq!(location(&response), "/");
    let cookie = session_cookie(response.headers());
    let page = body(app.get("/account", Some(&cookie)).await).await;
    assert!(page.contains("Regenerate recovery codes"), "{page}");

    let wrong = format!("code={}", wrong_code(&key()));
    let response = app.post("/account/totp/recovery", &wrong, Some(&cookie)).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(app.store.recovery_codes_left().await.unwrap(), 1, "nothing replaced");

    let response =
        app.post("/account/totp/recovery", &format!("code={RECOVERY}"), Some(&cookie)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let codes = recovery_codes(&body(response).await);
    assert_eq!(codes.len(), RECOVERY_CODES);
    assert_eq!(app.store.recovery_codes_left().await.unwrap(), 10);
    assert_eq!(app.store.totp().await.unwrap().unwrap().secret.expose(), KEY, "still on, same key");

    // The old code no longer logs in; a new one does.
    let pending = app.password_step().await;
    let response = app.submit_code(&pending, RECOVERY).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let response = app.submit_code(&pending, codes.first().unwrap()).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(location(&response), "/");
}
