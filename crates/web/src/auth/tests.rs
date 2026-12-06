use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use argon2::password_hash::PasswordHasher;
use argon2::{Algorithm, Argon2, Params, Version};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, HeaderValue, Request, StatusCode, header};
use axum::response::Response;
use tempfile::TempDir;
use tokio::task::JoinSet;
use tower::ServiceExt;
use tower_sessions::session::Id;
use tower_sessions::session_store::SessionStore;
use valycheck_store::{Admin, Store};

mod totp;

use super::limiter::MAX_FAILURES;
use super::{
    AuthConfig, Clock, HashGate, NewAdmin, SetupForm, client_ip, hash_password, is_base_origin,
    is_public, is_same_origin, verify_password,
};
use crate::test_support::{capture_logs, state};
use crate::{AppState, BaseUrl, router};

const HOST: &str = "valycheck.test";
const ORIGIN: &str = "http://valycheck.test";
const USERNAME: &str = "admin";
const PASSWORD: &str = "correct horse battery";

/// A clock that follows the system's until a test pins it.
#[derive(Debug, Default)]
struct TestClock(Mutex<Option<SystemTime>>);

impl TestClock {
    fn set(&self, at: SystemTime) {
        *self.0.lock().unwrap() = Some(at);
    }
}

impl Clock for TestClock {
    fn now(&self) -> SystemTime {
        self.0.lock().unwrap().unwrap_or_else(SystemTime::now)
    }
}

struct App {
    router: Router,
    store: Store,
    clock: Arc<TestClock>,
    _dir: TempDir,
}

impl App {
    async fn new(config: AuthConfig) -> Self {
        Self::build(config, |state| state).await
    }

    /// An app over the state `setup` makes of the default one.
    async fn build(config: AuthConfig, setup: impl FnOnce(AppState) -> AppState) -> Self {
        let (state, dir) = state().await;
        let store = state.store;
        let clock = Arc::new(TestClock::default());
        let mut state = setup(AppState::new(store.clone(), config));
        state.clock = clock.clone();
        Self { router: router(state), store, clock, _dir: dir }
    }

    /// An app whose admin's hash uses the cheapest argon2id parameters, so
    /// tests that log in stay fast in debug builds.
    async fn with_admin(config: AuthConfig) -> Self {
        Self::with_admin_in(Self::new(config).await).await
    }

    /// `app` with the admin of [`App::with_admin`].
    async fn with_admin_in(app: Self) -> Self {
        let params = Params::new(Params::MIN_M_COST, 1, 1, None).unwrap();
        let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
        let password_hash = argon2.hash_password(PASSWORD.as_bytes()).unwrap().to_string();
        let admin = Admin { username: USERNAME.to_owned(), password_hash };
        assert!(app.store.create_admin(&admin).await.unwrap());
        app
    }

    async fn send(&self, request: Request<Body>) -> Response {
        self.router.clone().oneshot(request).await.unwrap()
    }

    async fn get(&self, uri: &str, cookie: Option<&str>) -> Response {
        self.send(with_cookie(Request::get(uri), cookie).body(Body::empty()).unwrap()).await
    }

    /// A form post from one of valycheck's own pages: `Origin` matches `Host`.
    async fn post(&self, uri: &str, form: &str, cookie: Option<&str>) -> Response {
        self.send(form_post(uri, form, cookie)).await
    }

    /// Sends every request at once and returns the statuses.
    async fn send_all(&self, requests: impl Iterator<Item = Request<Body>>) -> Vec<StatusCode> {
        let mut set = JoinSet::new();
        for request in requests {
            set.spawn(self.router.clone().oneshot(request));
        }
        set.join_all().await.into_iter().map(|response| response.unwrap().status()).collect()
    }

    async fn login(&self, password: &str) -> Response {
        self.post("/login", &format!("username={USERNAME}&password={password}"), None).await
    }

    /// Logs in and returns the session cookie, as a `Cookie` header value.
    async fn session(&self) -> String {
        let response = self.login(PASSWORD).await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        session_cookie(response.headers())
    }
}

fn form_post(uri: &str, form: &str, cookie: Option<&str>) -> Request<Body> {
    with_cookie(Request::post(uri), cookie)
        .header(header::HOST, HOST)
        .header(header::ORIGIN, ORIGIN)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(form.to_owned()))
        .unwrap()
}

/// How many of `statuses` are `401`s, checking the rest are `429`s.
fn refused_after_checking(statuses: &[StatusCode]) -> usize {
    for status in statuses {
        assert!(
            matches!(*status, StatusCode::UNAUTHORIZED | StatusCode::TOO_MANY_REQUESTS),
            "{statuses:?}"
        );
    }
    statuses.iter().filter(|status| **status == StatusCode::UNAUTHORIZED).count()
}

fn with_cookie(
    builder: axum::http::request::Builder,
    cookie: Option<&str>,
) -> axum::http::request::Builder {
    match cookie {
        Some(cookie) => builder.header(header::COOKIE, cookie),
        None => builder,
    }
}

fn session_cookie(headers: &HeaderMap) -> String {
    let set = headers.get(header::SET_COOKIE).unwrap().to_str().unwrap();
    set.split(';').next().unwrap().to_owned()
}

fn location(response: &Response) -> &str {
    response.headers().get(header::LOCATION).unwrap().to_str().unwrap()
}

async fn body(response: Response) -> String {
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[tokio::test]
async fn unauthenticated_requests_go_to_the_login_page() {
    let app = App::with_admin(AuthConfig::default()).await;
    for uri in ["/", "/monitors/1", "/monitors/events", "/metricsx"] {
        let response = app.get(uri, None).await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER, "{uri}");
        assert_eq!(location(&response), "/login", "{uri}");
    }

    let htmx = Request::get("/").header("hx-request", "true").body(Body::empty()).unwrap();
    let response = app.send(htmx).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(response.headers().get("hx-redirect").unwrap(), "/login");
}

#[tokio::test]
async fn public_paths_need_no_login() {
    let app = App::with_admin(AuthConfig::default()).await;
    for (uri, status) in [
        ("/healthz", StatusCode::OK),
        ("/assets/app.css", StatusCode::OK),
        ("/login", StatusCode::OK),
        // Not routed yet: the fallback answers, not the guard.
        ("/push/token", StatusCode::NOT_FOUND),
        ("/metrics", StatusCode::OK),
        ("/metrics/monitors", StatusCode::OK),
        // The admin exists, so the setup page is gone.
        ("/setup", StatusCode::NOT_FOUND),
    ] {
        assert_eq!(app.get(uri, None).await.status(), status, "{uri}");
    }
}

#[tokio::test]
async fn login_ok_sets_a_strict_secure_cookie_that_lets_requests_through() {
    let app = App::with_admin(AuthConfig::default()).await;
    let response = app.login(PASSWORD).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(location(&response), "/");
    let set = response.headers().get(header::SET_COOKIE).unwrap().to_str().unwrap();
    assert!(set.starts_with("valycheck_session="), "{set}");
    for attribute in ["HttpOnly", "SameSite=Strict", "Secure", "Path=/"] {
        assert!(set.contains(attribute), "{set} lacks {attribute}");
    }

    let cookie = session_cookie(response.headers());
    // Past the guard: the monitor list, not a redirect.
    assert_eq!(app.get("/", Some(&cookie)).await.status(), StatusCode::OK);
    let again = app.get("/login", Some(&cookie)).await;
    assert_eq!(again.status(), StatusCode::SEE_OTHER);
    assert_eq!(location(&again), "/");
}

#[tokio::test]
async fn insecure_cookie_can_be_configured() {
    let app = App::with_admin(AuthConfig { secure_cookie: false }).await;
    let response = app.login(PASSWORD).await;
    let set = response.headers().get(header::SET_COOKIE).unwrap().to_str().unwrap();
    assert!(set.contains("SameSite=Strict") && !set.contains("Secure"), "{set}");
}

#[tokio::test]
async fn login_fails_on_a_wrong_password_or_username() {
    let app = App::with_admin(AuthConfig::default()).await;
    for form in ["username=admin&password=wrong", "username=root&password=correct+horse+battery"] {
        let response = app.post("/login", form, None).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{form}");
        assert!(response.headers().get(header::SET_COOKIE).is_none(), "{form}");
        assert!(body(response).await.contains("Wrong username or password."), "{form}");
    }
}

#[tokio::test]
async fn repeated_failures_lock_the_login_even_with_the_right_password() {
    let app = App::with_admin(AuthConfig::default()).await;
    for _ in 0..MAX_FAILURES {
        assert_eq!(app.login("wrong").await.status(), StatusCode::UNAUTHORIZED);
    }
    let response = app.login("correct+horse+battery").await;
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(response.headers().contains_key(header::RETRY_AFTER));
    assert!(response.headers().get(header::SET_COOKIE).is_none());
}

#[tokio::test]
async fn concurrent_wrong_logins_reach_verification_at_most_max_failures_times() {
    let app = App::with_admin(AuthConfig::default()).await;
    let attempts = MAX_FAILURES * 3;
    let requests = (0..attempts).map(|_| form_post("/login", "username=admin&password=x", None));
    let statuses = app.send_all(requests).await;
    assert_eq!(statuses.len(), usize::try_from(attempts).unwrap());
    let verified = refused_after_checking(&statuses);
    assert_eq!(verified, usize::try_from(MAX_FAILURES).unwrap(), "{statuses:?}");
}

#[tokio::test]
async fn argon2_jobs_never_run_past_the_gate_bound() {
    const BOUND: usize = 2;
    let gate: &'static HashGate = Box::leak(Box::new(HashGate::new(BOUND)));
    let running = Arc::new(AtomicUsize::new(0));
    let most = Arc::new(AtomicUsize::new(0));
    let mut set = JoinSet::new();
    for _ in 0..BOUND * 4 {
        let (running, most) = (running.clone(), most.clone());
        set.spawn(gate.run(move || {
            let now = running.fetch_add(1, Ordering::SeqCst).saturating_add(1);
            most.fetch_max(now, Ordering::SeqCst);
            // Stands in for a hash, so the jobs overlap if the gate lets them.
            std::thread::sleep(Duration::from_millis(20));
            running.fetch_sub(1, Ordering::SeqCst);
        }));
    }
    for result in set.join_all().await {
        result.unwrap();
    }
    let most = most.load(Ordering::SeqCst);
    assert!((1..=BOUND).contains(&most), "{most} jobs ran at once");
}

#[tokio::test]
async fn a_store_failure_during_login_is_logged_once() {
    let app = App::with_admin(AuthConfig::default()).await;
    app.store.close().await;
    let (_guard, logs) = capture_logs();
    let response = app.login(PASSWORD).await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let logs = logs.text();
    let errors = logs
        .lines()
        .filter(|line| line.contains("ERROR") && line.contains("auth request failed"))
        .count();
    assert_eq!(errors, 1, "{logs}");
    assert!(!body(response).await.contains("closed"), "the cause stays out of the page");
}

#[test]
fn the_client_is_the_peer_unless_the_peer_is_a_trusted_proxy() {
    let ip = |text: &str| text.parse::<IpAddr>().unwrap();
    let forwarded = |value: &'static str| {
        let mut map = HeaderMap::new();
        map.insert("x-forwarded-for", HeaderValue::from_static(value));
        map
    };
    let (proxy, client, forged) = (ip("10.0.0.1"), ip("203.0.113.7"), ip("198.51.100.9"));
    let trusted = [proxy, ip("10.0.0.2")];

    // Off by default: the header is ignored, the peer is the client.
    assert_eq!(client_ip(Some(proxy), &forwarded("203.0.113.7"), &[]), Some(proxy));
    // A trusted proxy names the client.
    assert_eq!(client_ip(Some(proxy), &forwarded("203.0.113.7"), &trusted), Some(client));
    assert_eq!(
        client_ip(Some(ip("::ffff:10.0.0.1")), &forwarded("203.0.113.7"), &trusted),
        Some(client)
    );
    assert_eq!(client_ip(Some(proxy), &forwarded("203.0.113.7, 10.0.0.2"), &trusted), Some(client));
    // A forged header from an untrusted peer is ignored.
    assert_eq!(client_ip(Some(client), &forwarded("198.51.100.9"), &trusted), Some(client));
    // So is what the client wrote before the proxy appended its address.
    assert_eq!(
        client_ip(Some(proxy), &forwarded("198.51.100.9, 203.0.113.7"), &trusted),
        Some(client)
    );
    assert_ne!(
        client_ip(Some(proxy), &forwarded("198.51.100.9, 203.0.113.7"), &trusted),
        Some(forged)
    );
    // Nothing usable forwarded: the proxy itself.
    assert_eq!(client_ip(Some(proxy), &forwarded("unknown"), &trusted), Some(proxy));
    assert_eq!(client_ip(Some(proxy), &HeaderMap::new(), &trusted), Some(proxy));
    assert_eq!(client_ip(None, &forwarded("203.0.113.7"), &trusted), None);
}

#[tokio::test]
async fn behind_a_trusted_proxy_each_forwarded_client_has_its_own_limit() {
    let proxy: IpAddr = "10.0.0.1".parse().unwrap();
    let app =
        App::build(AuthConfig::default(), |state| state.with_trusted_proxies(vec![proxy])).await;
    let app = App::with_admin_in(app).await;
    let login = |password: &str, client: &'static str| {
        let mut request =
            form_post("/login", &format!("username={USERNAME}&password={password}"), None);
        request.extensions_mut().insert(ConnectInfo(SocketAddr::new(proxy, 40000)));
        request.headers_mut().insert("x-forwarded-for", HeaderValue::from_static(client));
        request
    };
    for _ in 0..MAX_FAILURES {
        let response = app.send(login("wrong", "203.0.113.7")).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    let locked = app.send(login("correct+horse+battery", "203.0.113.7")).await;
    assert_eq!(locked.status(), StatusCode::TOO_MANY_REQUESTS);
    let other = app.send(login("correct+horse+battery", "203.0.113.8")).await;
    assert_eq!(other.status(), StatusCode::SEE_OTHER, "another client behind the proxy");
}

#[tokio::test]
async fn logout_ends_the_session() {
    let app = App::with_admin(AuthConfig::default()).await;
    let cookie = app.session().await;
    let logout = Request::post("/logout")
        .header("hx-request", "true")
        .header(header::COOKIE, &cookie)
        .body(Body::empty())
        .unwrap();
    let response = app.send(logout).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(location(&response), "/login");

    let after = app.get("/", Some(&cookie)).await;
    assert_eq!(after.status(), StatusCode::SEE_OTHER);
    assert_eq!(location(&after), "/login");
}

#[tokio::test]
async fn mutating_request_without_htmx_or_same_origin_is_rejected() {
    let app = App::with_admin(AuthConfig::default()).await;
    let cookie = app.session().await;
    for origin in [None, Some("https://evil.example"), Some("null")] {
        let mut request =
            Request::post("/logout").header(header::HOST, HOST).header(header::COOKIE, &cookie);
        if let Some(origin) = origin {
            request = request.header(header::ORIGIN, origin);
        }
        let response = app.send(request.body(Body::empty()).unwrap()).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{origin:?}");
    }
    // The session survived every refused logout.
    assert_eq!(app.get("/", Some(&cookie)).await.status(), StatusCode::OK);

    let login = Request::post("/login")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(format!("username={USERNAME}&password=x")))
        .unwrap();
    assert_eq!(app.send(login).await.status(), StatusCode::FORBIDDEN);

    // Push clients are scripts: no CSRF check (the fallback answers).
    let push = Request::post("/push/token").body(Body::empty()).unwrap();
    assert_eq!(app.send(push).await.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn setup_creates_the_admin_once_and_logs_it_in() {
    let app = App::new(AuthConfig::default()).await;
    let response = app.get("/login", None).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(location(&response), "/setup");
    assert!(body(app.get("/setup", None).await).await.contains("Create admin"));

    let mismatch = "username=admin&password=correct+horse+battery&confirm=other";
    let response = app.post("/setup", mismatch, None).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body(response).await.contains("The passwords do not match."));
    assert_eq!(app.store.admin().await.unwrap(), None);

    let form = "username=+admin+&password=correct+horse+battery&confirm=correct+horse+battery";
    let response = app.post("/setup", form, None).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(location(&response), "/");
    let cookie = session_cookie(response.headers());
    assert_eq!(app.get("/", Some(&cookie)).await.status(), StatusCode::OK);

    let admin = app.store.admin().await.unwrap().unwrap();
    assert_eq!(admin.username, USERNAME);
    assert!(admin.password_hash.starts_with("$argon2id$"), "{admin:?}");
    assert!(verify_password(PASSWORD.to_owned(), admin.password_hash).await.unwrap());

    assert_eq!(app.get("/setup", None).await.status(), StatusCode::NOT_FOUND);
    assert_eq!(app.post("/setup", form, None).await.status(), StatusCode::NOT_FOUND);
}

#[test]
fn public_paths() {
    for path in [
        "/healthz",
        "/assets/app.css",
        "/push/abc",
        "/metrics",
        "/metrics/monitors",
        "/badge/a/status.svg",
    ] {
        assert!(is_public(path), "{path}");
    }
    for path in ["/", "/logout", "/metricsx", "/assets", "/push", "/healthz/x"] {
        assert!(!is_public(path), "{path}");
    }
}

#[test]
fn same_origin_compares_origin_with_host() {
    let headers = |origin: &'static str, host: &'static str| {
        let mut map = HeaderMap::new();
        map.insert(header::ORIGIN, HeaderValue::from_static(origin));
        map.insert(header::HOST, HeaderValue::from_static(host));
        map
    };
    assert!(is_same_origin(&headers("http://localhost:3001", "localhost:3001")));
    assert!(is_same_origin(&headers("https://Status.Example", "status.example")));
    assert!(!is_same_origin(&headers("http://localhost:3002", "localhost:3001")));
    assert!(!is_same_origin(&headers("https://evil.example", "status.example")));
    assert!(!is_same_origin(&headers("null", "status.example")));
    assert!(!is_same_origin(&HeaderMap::new()));
}

#[test]
fn base_origin_is_the_scheme_and_authority_of_the_base_url() {
    let origin = |value: &'static str| {
        let mut map = HeaderMap::new();
        map.insert(header::ORIGIN, HeaderValue::from_static(value));
        map
    };
    let base: BaseUrl = "https://status.example/valycheck".parse().unwrap();
    let base = Some(&base);
    let plain: BaseUrl = "https://status.example".parse().unwrap();
    assert!(is_base_origin(&origin("https://status.example"), base));
    assert!(is_base_origin(&origin("https://Status.Example"), Some(&plain)));
    assert!(!is_base_origin(&origin("http://status.example"), base));
    assert!(!is_base_origin(&origin("https://status.example.evil"), base));
    assert!(!is_base_origin(&origin("https://status.example"), None));
    assert!(!is_base_origin(&HeaderMap::new(), base));
}

#[tokio::test]
async fn a_form_post_through_a_proxy_passes_with_the_base_url() {
    let (state, _dir) = state().await;
    let app = router(state.with_base_url("https://status.example/".parse().unwrap()));
    let post = |origin: &'static str| {
        Request::post("/logout")
            .header(header::HOST, "127.0.0.1:3001")
            .header(header::ORIGIN, origin)
            .body(Body::empty())
            .unwrap()
    };
    let response = app.clone().oneshot(post("https://status.example")).await.unwrap();
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    let response = app.oneshot(post("https://evil.example")).await.unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[test]
fn setup_form_is_validated() {
    let parse = |username: &str, password: &str, confirm: &str| {
        let form = SetupForm {
            username: username.to_owned(),
            password: password.to_owned(),
            confirm: confirm.to_owned(),
        };
        NewAdmin::parse(form).map(|new| new.username)
    };
    assert_eq!(parse(" admin ", PASSWORD, PASSWORD), Ok("admin".to_owned()));
    assert!(parse("  ", PASSWORD, PASSWORD).is_err());
    assert!(parse(&"a".repeat(65), PASSWORD, PASSWORD).is_err());
    assert!(parse("admin", "short", "short").is_err());
    assert!(parse("admin", PASSWORD, "other").is_err());
    let long = "p".repeat(1025);
    assert!(parse("admin", &long, &long).is_err());
}

#[test]
fn hashes_are_argon2id_with_a_random_salt() {
    let one = hash_password(PASSWORD).unwrap();
    assert!(one.starts_with("$argon2id$v=19$"), "{one}");
    assert_ne!(one, hash_password(PASSWORD).unwrap());
}

#[test]
fn credentials_report_which_rule_they_break() {
    use crate::auth::{InvalidCredentials, check_credentials};
    assert_eq!(check_credentials("admin", PASSWORD), Ok(()));
    assert_eq!(check_credentials("", PASSWORD), Err(InvalidCredentials::NoUsername));
    let long = "a".repeat(65);
    assert_eq!(check_credentials(&long, PASSWORD), Err(InvalidCredentials::UsernameTooLong));
    assert_eq!(check_credentials("admin", "short"), Err(InvalidCredentials::PasswordTooShort));
    let huge = "p".repeat(4096);
    assert_eq!(check_credentials("admin", &huge), Err(InvalidCredentials::PasswordTooLong));
    assert_eq!(
        InvalidCredentials::PasswordTooShort.to_string(),
        "The password needs at least 12 characters."
    );
}

/// Moves time forward by `passed` for the session `cookie` names. The
/// clock the session extension reads is the test's, so it is moved; the
/// session's stored expiry is compared with the real clock by
/// tower-sessions' store, which cannot be moved, so it is pulled back by as
/// much instead.
async fn pass_time(app: &App, cookie: &str, passed: Duration) {
    app.clock.set(app.clock.now().checked_add(passed).unwrap());
    let sessions = app.store.sessions();
    let id = cookie.split('=').nth(1).unwrap().parse::<Id>().unwrap();
    let mut record = sessions.load(&id).await.unwrap().expect("the session is stored");
    record.expiry_date = record.expiry_date.checked_sub(passed.try_into().unwrap()).unwrap();
    sessions.save(&record).await.unwrap();
}

#[tokio::test]
async fn requests_extend_the_session_at_most_once_per_interval() {
    let app = App::with_admin(AuthConfig::default()).await;
    app.clock.set(SystemTime::UNIX_EPOCH + Duration::from_hours(500));
    let cookie = app.session().await;

    // A request every half hour for ten hours. Each finds the admin signed
    // in, and the session is saved, which sets the cookie again, only when
    // an hour or more has passed since the last save: at the first request,
    // which is the first after signing in, then every second one.
    let mut saves = 0;
    for _ in 1..=20 {
        pass_time(&app, &cookie, Duration::from_mins(30)).await;
        let response = app.get("/", Some(&cookie)).await;
        assert_eq!(response.status(), StatusCode::OK);
        saves += usize::from(response.headers().contains_key(header::SET_COOKIE));
    }
    assert_eq!(saves, 10, "one save an hour, not one a request");
}

#[tokio::test]
async fn the_session_lives_a_week_after_the_last_request_not_after_signing_in() {
    let app = App::with_admin(AuthConfig::default()).await;
    let cookie = app.session().await;

    // A request every six days keeps the session for twelve, twice the week
    // it would have lasted from the sign-in alone.
    for _ in 0..2 {
        pass_time(&app, &cookie, Duration::from_hours(24 * 6)).await;
        let response = app.get("/", Some(&cookie)).await;
        assert_eq!(response.status(), StatusCode::OK, "still the admin's");
    }

    // Eight days without a request: a week after the last one.
    pass_time(&app, &cookie, Duration::from_hours(24 * 8)).await;
    let response = app.get("/", Some(&cookie)).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(location(&response), "/login");
}
