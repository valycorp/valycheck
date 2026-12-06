//! Single-admin authentication: the login, logout and one-time setup pages,
//! the session cookie, login rate limiting, and the two middlewares every
//! request passes through.
//!
//! - [`csrf`] refuses a mutating request (any method but `GET`, `HEAD`,
//!   `OPTIONS` and `TRACE`) unless it carries `HX-Request: true` or an
//!   `Origin` naming the host it was sent to, or the origin of the base URL
//!   valycheck is reached at behind a proxy. With the cookie's
//!   `SameSite=Strict` that is the whole CSRF defence: a cross-site page can
//!   neither send the cookie nor add a custom header without a CORS preflight,
//!   which valycheck never grants. `/push/` is exempt, as push clients are
//!   scripts that authenticate with the token in the URL.
//! - [`require_admin`] lets a request through when its path is public or its
//!   session is the admin's, and extends such a session ([`touch`]), at
//!   most once an hour. Anything else goes to the login page: a `303` for a
//!   browser, or a `401` with `HX-Redirect` for htmx.
//!
//! The public paths are `/healthz`, `/assets/*`, `/push/*`, `/metrics`,
//! `/metrics/*`, `/status/*` (status pages), `/badge/*` (badges), `/api/*`
//! (the JSON API, which checks API tokens itself), `/login`, `/login/code`
//! (the second factor, when TOTP is on) and `/setup`. `/setup` exists only while there is no admin account: it creates
//! one and logs it in.
//!
//! The metrics endpoints are open to the session guard, which suits the
//! default `127.0.0.1` bind. For a public bind they take an optional bearer
//! token, checked by the metrics handlers themselves: Prometheus sends
//! `Authorization: Bearer` and keeps no cookie.

mod limiter;
mod second_factor;
mod totp;

use std::error::Error;
use std::fmt::{self, Display};
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant, SystemTime};

use argon2::Argon2;
use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use axum::extract::{ConnectInfo, FromRequestParts, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use maud::Markup;
use serde::Deserialize;
use tokio::sync::Semaphore;
use tower_sessions::cookie::SameSite;
use tower_sessions::cookie::time::Duration as CookieDuration;
use tower_sessions::session_store::ExpiredDeletion;
use tower_sessions::{Expiry, Session, SessionManagerLayer};
use valycheck_store::{Admin, Sessions, Store};

pub(crate) use self::limiter::Limiter;
use crate::views::{self, Flash, FlashKind};
use crate::{AppState, BaseUrl};

/// The session cookie's name.
const SESSION_COOKIE: &str = "valycheck_session";
/// The session key that marks a logged-in admin.
const ADMIN_KEY: &str = "admin";
/// The session key holding when the admin's session was last extended, in
/// Unix seconds.
const TOUCHED_KEY: &str = "touched";
/// A session ends after this long without an authenticated request.
///
/// tower-sessions (0.15) does not treat a request as activity: it sets a
/// session's expiry when the session is written, that long from the moment
/// of the write (`Expiry::OnInactivity`), and its store serves the session
/// only while that expiry is ahead of the clock. So the timeout runs from
/// the last write, and only because [`touch`] writes the session does a
/// request extend it. Without that, an admin who signs in daily is sent to
/// the login page exactly a week after signing in.
const IDLE_TIMEOUT: CookieDuration = CookieDuration::days(7);
/// How long, in seconds, since the last extension of a session before an
/// authenticated request extends it again, so the session is written at
/// most this often however many requests arrive. A session therefore
/// outlives its last request by [`IDLE_TIMEOUT`] to [`IDLE_TIMEOUT`] plus
/// this.
const TOUCH_INTERVAL_SECS: i64 = 60 * 60;
/// The shortest password the setup page accepts, in characters.
const MIN_PASSWORD_CHARS: usize = 12;
/// The longest password hashed or verified, in bytes, so a huge form field
/// cannot pin a CPU.
const MAX_PASSWORD_BYTES: usize = 1024;
/// The longest username, in characters.
const MAX_USERNAME_CHARS: usize = 64;
/// Argon2 hashes and verifications run at once, process-wide. Each takes
/// about 19 MiB and a core, and login and setup are open to anyone.
const MAX_CONCURRENT_HASHES: usize = 2;

/// The gate every argon2 job of the login and setup pages goes through.
static HASHING: HashGate = HashGate::new(MAX_CONCURRENT_HASHES);

/// How the session cookie is set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuthConfig {
    /// Mark the cookie `Secure`, so browsers send it over HTTPS only. On by
    /// default; turn it off only to serve plain HTTP on a trusted network
    /// (browsers already accept a `Secure` cookie from `http://localhost`).
    pub secure_cookie: bool,
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self { secure_cookie: true }
    }
}

/// The login, logout and setup routes.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/login", get(login_page).post(login))
        .route("/logout", post(logout))
        .route("/setup", get(setup_page).post(setup))
        .merge(second_factor::routes())
}

/// The session layer: a `SameSite=Strict`, `HttpOnly` cookie over the
/// store's session table.
pub(crate) fn session_layer(store: &Store, config: AuthConfig) -> SessionManagerLayer<Sessions> {
    SessionManagerLayer::new(store.sessions())
        .with_name(SESSION_COOKIE)
        .with_same_site(SameSite::Strict)
        .with_http_only(true)
        .with_secure(config.secure_cookie)
        .with_expiry(Expiry::OnInactivity(IDLE_TIMEOUT))
}

/// Refuses a mutating request that neither htmx nor a same-origin page sent.
///
/// `/api/` is exempt: it answers only a bearer token, which a browser never
/// attaches on its own, so a forged request gets the API's JSON `401`.
pub(crate) async fn csrf(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let path = request.uri().path();
    let exempt =
        request.method().is_safe() || path.starts_with("/push/") || path.starts_with("/api/");
    let headers = request.headers();
    if exempt
        || is_htmx(headers)
        || is_same_origin(headers)
        || is_base_origin(headers, state.base_url.as_ref())
    {
        return next.run(request).await;
    }
    views::error_page(StatusCode::FORBIDDEN, "This request did not come from a valycheck page.")
        .into_response()
}

/// Sends a request that is neither public nor the admin's to the login
/// page. One that is the admin's extends the session ([`touch`]).
pub(crate) async fn require_admin(
    State(state): State<AppState>,
    session: Session,
    request: Request,
    next: Next,
) -> Response {
    if is_public(request.uri().path()) {
        return next.run(request).await;
    }
    match is_admin(&session).await {
        Ok(true) => {}
        Ok(false) => return to_login(request.headers()),
        Err(failure) => return failure.into_response(),
    }
    match touch(state.clock.as_ref(), &session).await {
        Ok(()) => next.run(request).await,
        Err(failure) => failure.into_response(),
    }
}

/// Extends the admin's `session` when its last extension is
/// [`TOUCH_INTERVAL_SECS`] or more before `now`, or it has none. The write
/// leaves the session modified, so tower-sessions saves it once the
/// response is made, which sets its expiry [`IDLE_TIMEOUT`] from then. A
/// request closer to the last extension writes nothing.
async fn touch(clock: &dyn Clock, session: &Session) -> Result<(), Failure> {
    let now = second_factor::unix_seconds(clock.now());
    let last = session.get::<i64>(TOUCHED_KEY).await.map_err(internal)?;
    if last.is_some_and(|last| now.saturating_sub(last) < TOUCH_INTERVAL_SECS) {
        return Ok(());
    }
    session.insert(TOUCHED_KEY, now).await.map_err(internal)
}

fn is_public(path: &str) -> bool {
    matches!(path, "/healthz" | "/login" | "/login/code" | "/setup" | "/metrics")
        || ["/assets/", "/push/", "/metrics/", "/status/", "/badge/", "/api/"]
            .iter()
            .any(|prefix| path.starts_with(prefix))
}

fn is_htmx(headers: &HeaderMap) -> bool {
    headers.get("hx-request").is_some_and(|value| value == "true")
}

/// Whether the `Origin` header names the host the request was sent to.
fn is_same_origin(headers: &HeaderMap) -> bool {
    let (Some(origin), Some(host)) = (headers.get(header::ORIGIN), headers.get(header::HOST))
    else {
        return false;
    };
    let (Ok(origin), Ok(host)) = (origin.to_str(), host.to_str()) else {
        return false;
    };
    origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"))
        .is_some_and(|authority| authority.eq_ignore_ascii_case(host))
}

/// Whether the `Origin` header is the origin of `base_url`, the public URL
/// valycheck is reached at, so form posts pass behind a proxy that rewrites
/// `Host`.
fn is_base_origin(headers: &HeaderMap, base_url: Option<&BaseUrl>) -> bool {
    let (Some(origin), Some(base)) = (headers.get(header::ORIGIN), base_url) else {
        return false;
    };
    origin.to_str().is_ok_and(|origin| origin.eq_ignore_ascii_case(base.origin()))
}

fn to_login(headers: &HeaderMap) -> Response {
    if is_htmx(headers) {
        (StatusCode::UNAUTHORIZED, [("hx-redirect", "/login")]).into_response()
    } else {
        Redirect::to("/login").into_response()
    }
}

async fn is_admin(session: &Session) -> Result<bool, Failure> {
    let admin = session.get::<bool>(ADMIN_KEY).await.map_err(internal)?;
    Ok(admin == Some(true))
}

/// Why a handler gave up, answered as an error page.
#[derive(Debug)]
enum Failure {
    /// The page does not exist (setup, once the admin does).
    NotFound,
    /// The store or a blocking task failed: the `500` page, its cause logged
    /// by [`views::internal`].
    Internal((StatusCode, Markup)),
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        match self {
            Self::NotFound => {
                views::error_page(StatusCode::NOT_FOUND, "There is no page at this address.")
            }
            Self::Internal(answer) => answer,
        }
        .into_response()
    }
}

/// [`Failure::Internal`], for `map_err`. The cause is logged, not shown: it
/// may name database internals.
fn internal(cause: impl Display) -> Failure {
    Failure::Internal(views::internal("auth request failed", cause))
}

/// Where the current time comes from: the system clock, or a fixed one in
/// tests, so expiry and TOTP steps can be checked at their boundaries.
pub(crate) trait Clock: fmt::Debug + Send + Sync {
    /// The current time.
    fn now(&self) -> SystemTime;
}

/// The system's wall clock.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }
}

/// The client's address, when the server was started with connection info:
/// the peer's, or, when the peer is a trusted proxy, the address it
/// forwarded (see [`client_ip`]).
struct ClientIp(Option<IpAddr>);

impl FromRequestParts<AppState> for ClientIp {
    type Rejection = std::convert::Infallible;

    fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        let peer = parts.extensions.get::<ConnectInfo<SocketAddr>>().map(|info| info.0.ip());
        let ip = client_ip(peer, &parts.headers, &state.trusted_proxies);
        std::future::ready(Ok(Self(ip)))
    }
}

/// The client behind `peer`. A peer that is not one of `trusted` is the
/// client, whatever it sends. A trusted proxy's `X-Forwarded-For` is read
/// from the right, skipping the trusted proxies, so a value the client wrote
/// itself further left is ignored; without a usable one the peer is the
/// client.
fn client_ip(peer: Option<IpAddr>, headers: &HeaderMap, trusted: &[IpAddr]) -> Option<IpAddr> {
    let peer = peer.map(|ip| ip.to_canonical())?;
    if !trusted.contains(&peer) {
        return Some(peer);
    }
    let hops: Vec<&str> = headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .collect();
    for hop in hops.into_iter().rev() {
        match hop.parse::<IpAddr>().map(|ip| ip.to_canonical()) {
            Ok(ip) if trusted.contains(&ip) => {}
            Ok(ip) => return Some(ip),
            Err(_) => break,
        }
    }
    Some(peer)
}

#[derive(Deserialize)]
struct LoginForm {
    username: String,
    password: String,
}

#[derive(Deserialize)]
struct SetupForm {
    username: String,
    password: String,
    confirm: String,
}

/// A setup form that passed validation.
struct NewAdmin {
    username: String,
    password: String,
}

impl NewAdmin {
    fn parse(form: SetupForm) -> Result<Self, &'static str> {
        let username = form.username.trim();
        check_credentials(username, &form.password).map_err(InvalidCredentials::message)?;
        if form.password != form.confirm {
            return Err("The passwords do not match.");
        }
        Ok(Self { username: username.to_owned(), password: form.password })
    }
}

/// A setup page rule that a new admin's username or password breaks. Its
/// `Display` is the message the setup page shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum InvalidCredentials {
    /// The username is empty.
    NoUsername,
    /// The username is over 64 characters.
    UsernameTooLong,
    /// The password is under 12 characters.
    PasswordTooShort,
    /// The password is over the byte limit argon2 is given.
    PasswordTooLong,
}

impl InvalidCredentials {
    const fn message(self) -> &'static str {
        match self {
            Self::NoUsername => "Choose a username.",
            Self::UsernameTooLong => "The username is too long: 64 characters at most.",
            Self::PasswordTooShort => "The password needs at least 12 characters.",
            Self::PasswordTooLong => "The password is too long.",
        }
    }
}

impl Display for InvalidCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl Error for InvalidCredentials {}

/// Checks a new admin's `username` (already trimmed) and `password`
/// against the rules the setup page applies.
///
/// # Errors
///
/// [`InvalidCredentials::NoUsername`] or [`InvalidCredentials::UsernameTooLong`]
/// for the username, then [`InvalidCredentials::PasswordTooShort`] or
/// [`InvalidCredentials::PasswordTooLong`] for the password.
pub fn check_credentials(username: &str, password: &str) -> Result<(), InvalidCredentials> {
    if username.is_empty() {
        return Err(InvalidCredentials::NoUsername);
    }
    if username.chars().count() > MAX_USERNAME_CHARS {
        return Err(InvalidCredentials::UsernameTooLong);
    }
    if password.chars().count() < MIN_PASSWORD_CHARS {
        return Err(InvalidCredentials::PasswordTooShort);
    }
    if password.len() > MAX_PASSWORD_BYTES {
        return Err(InvalidCredentials::PasswordTooLong);
    }
    Ok(())
}

/// Hashes `password` with argon2id at the crate's default parameters, as
/// a PHC string. Slow on purpose: async callers run it on a blocking
/// thread, a bounded number at a time.
///
/// # Errors
///
/// When argon2 fails, which it does only on inputs past its limits.
pub fn hash_password(password: &str) -> Result<String, argon2::password_hash::Error> {
    Argon2::default().hash_password(password.as_bytes()).map(|hash| hash.to_string())
}

/// Bounds how many argon2 jobs run at once, so a burst of unauthenticated
/// logins cannot fill the blocking pool and memory with them: past the
/// bound, requests wait their turn.
#[derive(Debug)]
struct HashGate(Semaphore);

/// Why a gated job did not run to its end.
type GateError = Box<dyn Error + Send + Sync>;

impl HashGate {
    const fn new(permits: usize) -> Self {
        Self(Semaphore::const_new(permits))
    }

    /// Runs `job` on a blocking thread once a permit is free. The permit
    /// goes with the job, so a request dropped while it runs still holds
    /// its place until the job ends.
    async fn run<T: Send + 'static>(
        &'static self,
        job: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, GateError> {
        let permit = self.0.acquire().await?;
        let result = tokio::task::spawn_blocking(move || {
            let value = job();
            drop(permit);
            value
        })
        .await?;
        Ok(result)
    }
}

/// Whether `password` matches the PHC string `hash`, through [`HASHING`]
/// since argon2 is slow on purpose.
async fn verify_password(password: String, hash: String) -> Result<bool, GateError> {
    if password.len() > MAX_PASSWORD_BYTES {
        return Ok(false);
    }
    HASHING
        .run(move || {
            PasswordHash::new(&hash).is_ok_and(|parsed| {
                Argon2::default().verify_password(password.as_bytes(), &parsed).is_ok()
            })
        })
        .await
}

/// Marks `session` as the admin's under a fresh id, so an id planted before
/// login is worthless after it. Expired sessions are cleared on the way.
async fn sign_in(store: &Store, session: &Session) -> Result<(), Failure> {
    store.sessions().delete_expired().await.map_err(internal)?;
    session.cycle_id().await.map_err(internal)?;
    session.insert(ADMIN_KEY, true).await.map_err(internal)
}

/// `GET /login`: the form, or on to setup (no admin yet) or the dashboard
/// (already logged in).
async fn login_page(State(state): State<AppState>, session: Session) -> Result<Response, Failure> {
    if state.store.admin().await.map_err(internal)?.is_none() {
        return Ok(Redirect::to("/setup").into_response());
    }
    if is_admin(&session).await? {
        return Ok(Redirect::to("/").into_response());
    }
    Ok(views::auth::login(None, "").into_response())
}

/// `POST /login`: checks the credentials, unless the client has failed too
/// often lately.
async fn login(
    State(state): State<AppState>,
    ClientIp(client): ClientIp,
    session: Session,
    Form(form): Form<LoginForm>,
) -> Result<Response, Failure> {
    let Some(admin) = state.store.admin().await.map_err(internal)? else {
        return Ok(Redirect::to("/setup").into_response());
    };
    let username = form.username.trim();
    // Counted as a failure until the password proves right, so guesses sent
    // at once cannot all pass before the first failures land.
    let attempt = match state.limiter.attempt(client, Instant::now()) {
        Ok(attempt) => attempt,
        Err(wait) => {
            let flash = Flash::new(FlashKind::Error, "Too many failed logins. Try again later.");
            return Ok(too_many_failures(wait, views::auth::login(Some(&flash), username)));
        }
    };
    // The hash is checked even for a wrong username, so the two failures
    // take the same time.
    let password_ok =
        verify_password(form.password, admin.password_hash).await.map_err(internal)?;
    if !(password_ok && username == admin.username) {
        attempt.fail();
        let flash = Flash::new(FlashKind::Error, "Wrong username or password.");
        let page = views::auth::login(Some(&flash), username);
        return Ok((StatusCode::UNAUTHORIZED, page).into_response());
    }
    // With TOTP on the code is still to come, and the earlier failures stay
    // until it is right.
    if state.store.totp().await.map_err(internal)?.is_some() {
        attempt.release();
        second_factor::await_code(&session, state.clock.now()).await?;
        return Ok(Redirect::to("/login/code").into_response());
    }
    attempt.succeed();
    sign_in(&state.store, &session).await?;
    Ok(Redirect::to("/").into_response())
}

/// `429` with `page` and a `Retry-After` of `wait`.
fn too_many_failures(wait: Duration, page: Markup) -> Response {
    let retry_after = wait.as_secs().max(1).to_string();
    (StatusCode::TOO_MANY_REQUESTS, [(header::RETRY_AFTER, retry_after)], page).into_response()
}

/// `POST /logout`: ends the session and deletes it from the store.
async fn logout(session: Session) -> Result<Response, Failure> {
    session.flush().await.map_err(internal)?;
    Ok(Redirect::to("/login").into_response())
}

/// `404` once an admin exists, so the setup page is gone for good.
async fn no_admin_yet(store: &Store) -> Result<(), Failure> {
    if store.admin().await.map_err(internal)?.is_some() {
        return Err(Failure::NotFound);
    }
    Ok(())
}

/// `GET /setup`: the form that creates the admin account.
async fn setup_page(State(state): State<AppState>) -> Result<Response, Failure> {
    no_admin_yet(&state.store).await?;
    Ok(views::auth::setup(None, "", MIN_PASSWORD_CHARS).into_response())
}

/// `POST /setup`: creates the admin account and logs it in.
async fn setup(
    State(state): State<AppState>,
    session: Session,
    Form(form): Form<SetupForm>,
) -> Result<Response, Failure> {
    no_admin_yet(&state.store).await?;
    let typed = form.username.trim().to_owned();
    let new = match NewAdmin::parse(form) {
        Ok(new) => new,
        Err(message) => {
            let flash = Flash::new(FlashKind::Error, message);
            let page = views::auth::setup(Some(&flash), &typed, MIN_PASSWORD_CHARS);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, page).into_response());
        }
    };
    let password = new.password;
    let password_hash =
        HASHING.run(move || hash_password(&password)).await.map_err(internal)?.map_err(internal)?;
    let admin = Admin { username: new.username, password_hash };
    // Another request may have created the admin since the check above.
    if !state.store.create_admin(&admin).await.map_err(internal)? {
        return Err(Failure::NotFound);
    }
    sign_in(&state.store, &session).await?;
    Ok(Redirect::to("/").into_response())
}

/// A session cookie for an admin signed in now, without a login: for tests
/// of routes behind the guard.
#[cfg(test)]
pub(crate) async fn admin_cookie(store: &Store) -> String {
    let sessions = std::sync::Arc::new(store.sessions());
    let session = Session::new(None, sessions, Some(Expiry::OnInactivity(IDLE_TIMEOUT)));
    session.insert(ADMIN_KEY, true).await.unwrap();
    session.save().await.unwrap();
    format!("{SESSION_COOKIE}={}", session.id().unwrap())
}

#[cfg(test)]
mod tests;
