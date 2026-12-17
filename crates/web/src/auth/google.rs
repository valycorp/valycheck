//! Sign in with Google: Google's OIDC authorization code flow, with PKCE.
//!
//! The ID token's signature is not checked: it comes straight from Google's token
//! endpoint over TLS, in answer to a request carrying the client secret (OIDC Core
//! 3.1.3.7, item 6). Nothing else may be handed the token to trust.

use std::fmt;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use axum::Router;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use data_encoding::BASE64URL_NOPAD;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use tower_sessions::Session;
use tower_sessions::cookie::time::Duration as CookieDuration;
use tower_sessions::cookie::{Cookie, SameSite};
use zeroize::Zeroizing;

use super::second_factor::{self, unix_seconds};
use super::{ClientIp, Failure, Limiter, internal, sign_in, too_many_failures};
use crate::views::{self, Flash, FlashKind};
use crate::{AppState, BaseUrl};

const AUTHORIZE_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const ISSUERS: [&str; 2] = ["https://accounts.google.com", "accounts.google.com"];
pub(super) const START_PATH: &str = "/login/google";
pub(super) const CALLBACK_PATH: &str = "/login/google/callback";
/// Holds the flow's state, nonce and PKCE verifier. `SameSite=Lax`, unlike the session
/// cookie, so the browser sends it on the redirect back from Google.
const FLOW_COOKIE: &str = "valycheck_google";
const FLOW_SECS: i64 = 600;
const TOKEN_TIMEOUT: Duration = Duration::from_secs(10);

/// The Google OAuth client that "Sign in with Google" uses, and the accounts it admits.
#[derive(Clone)]
pub struct GoogleLogin {
    client_id: Arc<str>,
    client_secret: Arc<Zeroizing<String>>,
    /// Lowercase.
    allowed_emails: Arc<[String]>,
    start_url: Arc<str>,
    redirect_uri: Arc<str>,
    token_url: Arc<str>,
    http: reqwest::Client,
    /// Apart from the password's, so failures at Google never lock the password out.
    limiter: Arc<Limiter>,
}

impl fmt::Debug for GoogleLogin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GoogleLogin")
            .field("client_id", &self.client_id)
            .field("client_secret", &"[redacted]")
            .field("allowed_emails", &self.allowed_emails)
            .field("redirect_uri", &self.redirect_uri)
            .finish_non_exhaustive()
    }
}

impl GoogleLogin {
    /// A client whose redirect URI is `base_url` + `/login/google/callback`, admitting
    /// the Google accounts whose verified email is one of `allowed_emails`.
    ///
    /// # Errors
    ///
    /// When the client ID or secret is empty, no email is allowed, an email has no `@`,
    /// or the HTTP client cannot be built.
    pub fn new(
        client_id: &str,
        client_secret: &str,
        allowed_emails: &[String],
        base_url: &BaseUrl,
    ) -> Result<Self, InvalidGoogleLogin> {
        let client_id = client_id.trim();
        if client_id.is_empty() {
            return Err(InvalidGoogleLogin::NoClientId);
        }
        if client_secret.trim().is_empty() {
            return Err(InvalidGoogleLogin::NoClientSecret);
        }
        let allowed_emails: Vec<String> =
            allowed_emails.iter().map(|email| email.trim().to_ascii_lowercase()).collect();
        if allowed_emails.is_empty() {
            return Err(InvalidGoogleLogin::NoAllowedEmails);
        }
        if let Some(bad) = allowed_emails.iter().find(|email| !is_email(email)) {
            return Err(InvalidGoogleLogin::InvalidEmail(bad.clone()));
        }
        let _ = rustls::crypto::ring::default_provider().install_default();
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(TOKEN_TIMEOUT)
            .build()
            .map_err(|e| InvalidGoogleLogin::Client(e.to_string()))?;
        Ok(Self {
            client_id: client_id.into(),
            client_secret: Arc::new(Zeroizing::new(client_secret.to_owned())),
            allowed_emails: allowed_emails.into(),
            start_url: format!("{base_url}{START_PATH}").into(),
            redirect_uri: format!("{base_url}{CALLBACK_PATH}").into(),
            token_url: TOKEN_URL.into(),
            http,
            limiter: Arc::default(),
        })
    }

    #[cfg(test)]
    pub(super) fn with_token_url(mut self, url: &str) -> Self {
        self.token_url = url.into();
        self
    }

    /// Where a sign-in starts. Absolute: the flow cookie must be set on the host Google
    /// sends the browser back to, whatever host the login page was opened on.
    pub(super) fn start_url(&self) -> &str {
        &self.start_url
    }

    fn authorize_url(&self, flow: &Flow) -> String {
        let query = [
            ("response_type", "code"),
            ("client_id", &self.client_id),
            ("redirect_uri", &self.redirect_uri),
            ("scope", "openid email"),
            ("state", &flow.state),
            ("nonce", &flow.nonce),
            ("code_challenge", &flow.challenge()),
            ("code_challenge_method", "S256"),
        ]
        .iter()
        .map(|(key, value)| format!("{key}={}", utf8_percent_encode(value, NON_ALPHANUMERIC)))
        .collect::<Vec<_>>()
        .join("&");
        format!("{AUTHORIZE_URL}?{query}")
    }

    /// Trades `code` for the ID token.
    async fn exchange(&self, code: &str, verifier: &str) -> Result<String, String> {
        let form = [
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", &self.redirect_uri),
            ("client_id", &self.client_id),
            ("client_secret", self.client_secret.as_str()),
            ("code_verifier", verifier),
        ];
        let response = self
            .http
            .post(&*self.token_url)
            .form(&form)
            .send()
            .await
            .map_err(|e| e.without_url().to_string())?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("the token endpoint answered {status}"));
        }
        let body = response.bytes().await.map_err(|e| e.without_url().to_string())?;
        let token: TokenResponse = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
        Ok(token.id_token)
    }

    /// Whether Google confirms that the callback's browser holds an allowed account.
    async fn verify(
        &self,
        client: Option<IpAddr>,
        headers: &HeaderMap,
        query: Callback,
        now: SystemTime,
    ) -> Result<(), Refused> {
        let flow = Flow::from_headers(headers).ok_or(Refused::Stale)?;
        if query.error.is_some() {
            return Err(Refused::Cancelled);
        }
        let (Some(code), Some(returned)) = (query.code, query.state) else {
            return Err(Refused::Stale);
        };
        if !bool::from(flow.state.as_bytes().ct_eq(returned.as_bytes())) {
            return Err(Refused::Stale);
        }
        // Anyone can forge a matching cookie and `state`, so requests to Google are bounded
        // here: an attempt counts as a failure until it is succeeded.
        let attempt = self.limiter.attempt(client, Instant::now()).map_err(Refused::Limited)?;
        let id_token = self.exchange(&code, &flow.verifier).await.map_err(|cause| {
            tracing::warn!(%cause, "Google token exchange failed");
            Refused::Unconfirmed
        })?;
        let Some(claims) = Claims::from_id_token(&id_token) else {
            tracing::warn!("Google answered with an unreadable ID token");
            return Err(Refused::Unconfirmed);
        };
        self.admit(&claims, &flow.nonce, now).map_err(|why| {
            tracing::warn!(why, "Google sign-in refused");
            Refused::NotAllowed
        })?;
        attempt.succeed();
        Ok(())
    }

    /// The verified, allowed email `claims` name, or why they are refused.
    pub(super) fn admit<'c>(
        &self,
        claims: &'c Claims,
        nonce: &str,
        now: SystemTime,
    ) -> Result<&'c str, &'static str> {
        if !ISSUERS.contains(&claims.iss.as_str()) {
            return Err("wrong issuer");
        }
        if *claims.aud != *self.client_id {
            return Err("wrong audience");
        }
        if claims.exp <= unix_seconds(now) {
            return Err("expired");
        }
        if claims.nonce.as_deref() != Some(nonce) {
            return Err("wrong nonce");
        }
        let Some(email) = claims.email.as_deref().filter(|_| claims.email_verified) else {
            return Err("no verified email");
        };
        if !self.allowed_emails.iter().any(|allowed| allowed.eq_ignore_ascii_case(email)) {
            return Err("email not allowed");
        }
        Ok(email)
    }
}

fn is_email(value: &str) -> bool {
    value.split_once('@').is_some_and(|(user, domain)| !user.is_empty() && !domain.is_empty())
}

/// A Google login setting that cannot work; `Display` names the setting.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum InvalidGoogleLogin {
    /// The client ID is empty.
    NoClientId,
    /// The client secret is empty.
    NoClientSecret,
    /// No email may sign in.
    NoAllowedEmails,
    /// An allowed email is not an email address.
    InvalidEmail(String),
    /// The HTTP client for the token endpoint could not be built.
    Client(String),
}

impl fmt::Display for InvalidGoogleLogin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoClientId => f.write_str("VALYCHECK_GOOGLE_CLIENT_ID is empty"),
            Self::NoClientSecret => f.write_str("VALYCHECK_GOOGLE_CLIENT_SECRET is empty"),
            Self::NoAllowedEmails => {
                f.write_str("VALYCHECK_GOOGLE_ALLOWED_EMAILS must name at least one email")
            }
            Self::InvalidEmail(email) => {
                write!(f, "VALYCHECK_GOOGLE_ALLOWED_EMAILS: {email:?} is not an email address")
            }
            Self::Client(why) => write!(f, "cannot build the Google login HTTP client: {why}"),
        }
    }
}

impl std::error::Error for InvalidGoogleLogin {}

#[derive(Deserialize)]
struct TokenResponse {
    id_token: String,
}

/// The ID token claims checked; Google's `aud` is always a single string.
#[derive(Debug, Deserialize)]
pub(super) struct Claims {
    iss: String,
    aud: String,
    exp: i64,
    nonce: Option<String>,
    email: Option<String>,
    #[serde(default)]
    email_verified: bool,
}

impl Claims {
    pub(super) fn from_id_token(token: &str) -> Option<Self> {
        let payload = token.split('.').nth(1)?;
        let json = BASE64URL_NOPAD.decode(payload.trim_end_matches('=').as_bytes()).ok()?;
        serde_json::from_slice(&json).ok()
    }
}

/// One sign-in attempt's secrets, kept in the flow cookie until Google sends the browser back.
#[derive(Debug, PartialEq, Eq)]
struct Flow {
    state: String,
    nonce: String,
    verifier: String,
}

impl Flow {
    fn new() -> Result<Self, getrandom::Error> {
        Ok(Self { state: random()?, nonce: random()?, verifier: random()? })
    }

    fn challenge(&self) -> String {
        BASE64URL_NOPAD.encode(&Sha256::digest(self.verifier.as_bytes()))
    }

    fn cookie_value(&self) -> String {
        format!("{}.{}.{}", self.state, self.nonce, self.verifier)
    }

    fn parse(value: &str) -> Option<Self> {
        let mut parts = value.split('.').map(str::to_owned);
        let (Some(state), Some(nonce), Some(verifier), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return None;
        };
        let flow = Self { state, nonce, verifier };
        (!(flow.state.is_empty() || flow.nonce.is_empty() || flow.verifier.is_empty()))
            .then_some(flow)
    }

    fn from_headers(headers: &HeaderMap) -> Option<Self> {
        headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(Cookie::split_parse)
            .filter_map(Result::ok)
            .find(|cookie| cookie.name() == FLOW_COOKIE)
            .and_then(|cookie| Self::parse(cookie.value()))
    }
}

/// 256 random bits, base64url: 43 characters, as long as PKCE allows at its shortest.
fn random() -> Result<String, getrandom::Error> {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes)?;
    Ok(BASE64URL_NOPAD.encode(&bytes))
}

fn flow_cookie(value: String, secure: bool, max_age: CookieDuration) -> HeaderValue {
    let cookie = Cookie::build((FLOW_COOKIE, value))
        .path(START_PATH)
        .http_only(true)
        .secure(secure)
        .same_site(SameSite::Lax)
        .max_age(max_age)
        .build();
    HeaderValue::try_from(cookie.to_string()).unwrap_or(HeaderValue::from_static(""))
}

/// The start and callback routes; both answer `404` when Google login is off.
pub(super) fn routes() -> Router<AppState> {
    Router::new().route(START_PATH, get(start)).route(CALLBACK_PATH, get(callback))
}

async fn start(State(state): State<AppState>) -> Result<Response, Failure> {
    let Some(google) = &state.google else {
        return Err(Failure::NotFound);
    };
    if state.store.admin().await.map_err(internal)?.is_none() {
        return Ok(Redirect::to("/setup").into_response());
    }
    let flow = Flow::new().map_err(internal)?;
    let cookie = flow_cookie(
        flow.cookie_value(),
        state.auth.secure_cookie,
        CookieDuration::seconds(FLOW_SECS),
    );
    let mut response = Redirect::to(&google.authorize_url(&flow)).into_response();
    response.headers_mut().append(header::SET_COOKIE, cookie);
    Ok(response)
}

#[derive(Deserialize)]
struct Callback {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

/// Why a callback signs nobody in; `message` is shown on the login page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refused {
    Cancelled,
    Stale,
    Unconfirmed,
    NotAllowed,
    /// Too many failed attempts; the time to wait.
    Limited(Duration),
}

impl Refused {
    const fn status(self) -> StatusCode {
        match self {
            Self::Cancelled | Self::Stale => StatusCode::BAD_REQUEST,
            Self::Unconfirmed => StatusCode::BAD_GATEWAY,
            Self::NotAllowed => StatusCode::FORBIDDEN,
            Self::Limited(_) => StatusCode::TOO_MANY_REQUESTS,
        }
    }

    const fn message(self) -> &'static str {
        match self {
            Self::Cancelled => "Google sign-in was cancelled.",
            Self::Stale => "Google sign-in expired or was started elsewhere. Try again.",
            Self::Unconfirmed => "Google did not confirm the sign-in. Try again.",
            Self::NotAllowed => "That Google account may not sign in here.",
            Self::Limited(_) => "Too many failed Google sign-ins. Try again later.",
        }
    }

    fn page(self, google: &GoogleLogin) -> Response {
        let flash = Flash::new(FlashKind::Error, self.message());
        let page = views::auth::login(Some(&flash), "", Some(google.start_url()));
        match self {
            Self::Limited(wait) => too_many_failures(wait, page),
            _ => (self.status(), page).into_response(),
        }
    }
}

async fn callback(
    State(state): State<AppState>,
    ClientIp(client): ClientIp,
    session: Session,
    headers: HeaderMap,
    Query(query): Query<Callback>,
) -> Result<Response, Failure> {
    let Some(google) = state.google.clone() else {
        return Err(Failure::NotFound);
    };
    let mut response = match google.verify(client, &headers, query, state.clock.now()).await {
        Ok(()) => finish(&state, &session).await.map_or_else(IntoResponse::into_response, |next| {
            views::auth::continue_to(next).into_response()
        }),
        Err(refused) => refused.page(&google),
    };
    let clear = flow_cookie(String::new(), state.auth.secure_cookie, CookieDuration::ZERO);
    let response_headers = response.headers_mut();
    response_headers.append(header::SET_COOKIE, clear);
    response_headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

/// Signs the admin in once Google confirmed an allowed account; the path to continue to.
async fn finish(state: &AppState, session: &Session) -> Result<&'static str, Failure> {
    if state.store.admin().await.map_err(internal)?.is_none() {
        return Ok("/setup");
    }
    if state.store.totp().await.map_err(internal)?.is_some() {
        second_factor::await_code(session, state.clock.now()).await?;
        return Ok("/login/code");
    }
    sign_in(&state.store, session).await?;
    Ok("/")
}
