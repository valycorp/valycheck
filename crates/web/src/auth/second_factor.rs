//! The TOTP second factor in the web: the `/login/code` step after the
//! password, and the account page that turns it on and off.
//!
//! Failed codes count against the password's per-client limit, and a right password
//! does not clear it, so a stolen password buys no extra guesses. A new key is
//! stored only once a code from it confirms enrolment.

use std::ops::ControlFlow;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use maud::Markup;
use serde::Deserialize;
use tower_sessions::Session;
use valycheck_store::{Store, StoredTotp};

use super::totp::{self, Input, Secret};
use super::{ClientIp, Failure, internal, sign_in, too_many_failures};
use crate::AppState;
use crate::views::account::TotpView;
use crate::views::{self, Flash, FlashKind};

const PENDING_KEY: &str = "totp_pending";
const ENROL_KEY: &str = "totp_enrol";
/// How long a right password waits for its code.
pub(super) const PENDING_SECS: i64 = 300;

const WRONG_CODE: &str = "That code is not right. Check your authenticator app's clock.";
const USED_CODE: &str = "That code was used already. Wait for the next one.";

/// The login code step and the account page.
pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/login/code", get(code_page).post(submit_code))
        .route("/account", get(account_page))
        .route("/account/totp/enrol", post(enrol))
        .route("/account/totp/confirm", post(confirm))
        .route("/account/totp/disable", post(disable))
        .route("/account/totp/recovery", post(regenerate))
}

/// After a right password with TOTP on: the session, under a fresh id, awaits a code.
pub(super) async fn await_code(session: &Session, now: SystemTime) -> Result<(), Failure> {
    session.cycle_id().await.map_err(internal)?;
    let deadline = unix_seconds(now).saturating_add(PENDING_SECS);
    session.insert(PENDING_KEY, deadline).await.map_err(internal)
}

async fn awaiting_code(session: &Session, now: SystemTime) -> Result<bool, Failure> {
    let deadline = session.get::<i64>(PENDING_KEY).await.map_err(internal)?;
    Ok(deadline.is_some_and(|deadline| unix_seconds(now) < deadline))
}

/// `at` in Unix seconds; a time before 1970 is 0.
pub(super) fn unix_seconds(at: SystemTime) -> i64 {
    at.duration_since(UNIX_EPOCH)
        .map_or(0, |since| i64::try_from(since.as_secs()).unwrap_or(i64::MAX))
}

#[derive(Deserialize)]
struct CodeForm {
    code: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    Accepted,
    Refused(&'static str),
}

/// Checks `typed` against `totp`; an accepted code or recovery code is used up.
async fn check(
    store: &Store,
    totp: &StoredTotp,
    typed: &str,
    now: SystemTime,
) -> Result<Verdict, Failure> {
    match Input::parse(typed) {
        Input::Code(code) => {
            let secret = Secret::from_bytes(totp.secret.expose().to_vec());
            let now = totp::step_at(now);
            let used = u64::try_from(totp.last_step).ok();
            let Some(step) = secret.matching_step(code, now, used) else {
                let replay = secret.matching_step(code, now, None).is_some();
                return Ok(Verdict::Refused(if replay { USED_CODE } else { WRONG_CODE }));
            };
            let step = i64::try_from(step).map_err(internal)?;
            // Another request may have used the step or replaced the key since.
            if store.accept_totp_step(totp.secret.expose(), step).await.map_err(internal)? {
                Ok(Verdict::Accepted)
            } else {
                Ok(Verdict::Refused(USED_CODE))
            }
        }
        Input::Recovery(hash) => {
            if store.use_recovery_code(&hash).await.map_err(internal)? {
                Ok(Verdict::Accepted)
            } else {
                Ok(Verdict::Refused(WRONG_CODE))
            }
        }
    }
}

async fn code_page(State(state): State<AppState>, session: Session) -> Result<Response, Failure> {
    if !awaiting_code(&session, state.clock.now()).await? {
        return Ok(Redirect::to("/login").into_response());
    }
    Ok(views::auth::login_code(None).into_response())
}

async fn submit_code(
    State(state): State<AppState>,
    ClientIp(client): ClientIp,
    session: Session,
    Form(form): Form<CodeForm>,
) -> Result<Response, Failure> {
    let now = state.clock.now();
    if !awaiting_code(&session, now).await? {
        return Ok(Redirect::to("/login").into_response());
    }
    // Counted as a failure until the code proves right.
    let attempt = match state.limiter.attempt(client, Instant::now()) {
        Ok(attempt) => attempt,
        Err(wait) => {
            let flash = Flash::new(FlashKind::Error, "Too many failed logins. Try again later.");
            return Ok(too_many_failures(wait, views::auth::login_code(Some(&flash))));
        }
    };
    // Turned off meanwhile: the password was enough.
    if let Some(totp) = state.store.totp().await.map_err(internal)?
        && let Verdict::Refused(message) = check(&state.store, &totp, &form.code, now).await?
    {
        attempt.fail();
        let page = views::auth::login_code(Some(&Flash::new(FlashKind::Error, message)));
        return Ok((StatusCode::UNAUTHORIZED, page).into_response());
    }
    attempt.succeed();
    session.remove::<i64>(PENDING_KEY).await.map_err(internal)?;
    sign_in(&state.store, &session).await?;
    Ok(Redirect::to("/").into_response())
}

async fn enrolling(session: &Session) -> Result<Option<Secret>, Failure> {
    let key = session.get::<String>(ENROL_KEY).await.map_err(internal)?;
    Ok(key.as_deref().and_then(Secret::from_base32))
}

async fn account(
    state: &AppState,
    session: &Session,
    flash: Option<&Flash>,
) -> Result<Markup, Failure> {
    let admin =
        state.store.admin().await.map_err(internal)?.ok_or_else(|| internal("no admin account"))?;
    if state.store.totp().await.map_err(internal)?.is_some() {
        let left = state.store.recovery_codes_left().await.map_err(internal)?;
        return Ok(views::account::page_for(
            flash,
            &admin.username,
            &TotpView::On { recovery_left: left },
        ));
    }
    let Some(secret) = enrolling(session).await? else {
        return Ok(views::account::page_for(flash, &admin.username, &TotpView::Off));
    };
    let uri = secret.uri(&admin.username);
    let view = TotpView::Enrolling { uri: &uri, secret: &secret.to_base32() };
    Ok(views::account::page_for(flash, &admin.username, &view))
}

/// `GET /account`: never stored, as it may show the key being enrolled.
async fn account_page(
    State(state): State<AppState>,
    session: Session,
) -> Result<Response, Failure> {
    Ok(views::no_store(account(&state, &session, None).await?))
}

async fn refused(state: &AppState, session: &Session, message: &str) -> Result<Response, Failure> {
    let flash = Flash::new(FlashKind::Error, message);
    let page = account(state, session, Some(&flash)).await?;
    Ok(views::no_store((StatusCode::UNPROCESSABLE_ENTITY, page)))
}

async fn enrol(State(state): State<AppState>, session: Session) -> Result<Response, Failure> {
    if state.store.totp().await.map_err(internal)?.is_none() {
        let secret = Secret::generate().map_err(internal)?;
        session.insert(ENROL_KEY, secret.to_base32()).await.map_err(internal)?;
    }
    Ok(Redirect::to("/account").into_response())
}

async fn confirm(
    State(state): State<AppState>,
    session: Session,
    Form(form): Form<CodeForm>,
) -> Result<Response, Failure> {
    let Some(secret) = enrolling(&session).await? else {
        return Ok(Redirect::to("/account").into_response());
    };
    if state.store.totp().await.map_err(internal)?.is_some() {
        session.remove::<String>(ENROL_KEY).await.map_err(internal)?;
        return Ok(Redirect::to("/account").into_response());
    }
    let now = totp::step_at(state.clock.now());
    let Some(step) = Input::code(&form.code).and_then(|code| secret.matching_step(code, now, None))
    else {
        return refused(&state, &session, WRONG_CODE).await;
    };
    let codes = totp::recovery_codes().map_err(internal)?;
    let hashes: Vec<String> = codes.iter().map(|code| totp::recovery_hash(code)).collect();
    let step = i64::try_from(step).map_err(internal)?;
    let enabled =
        state.store.enable_totp(secret.as_bytes(), step, &hashes).await.map_err(internal)?;
    session.remove::<String>(ENROL_KEY).await.map_err(internal)?;
    // Another request turned it on first: these codes were never stored.
    if !enabled {
        return Ok(Redirect::to("/account").into_response());
    }
    Ok(views::no_store(views::account::recovery_codes(&codes)))
}

/// The stored factor once `typed` proves it, rate-limited like a login; `Break`
/// carries the response to send otherwise.
async fn verified_totp(
    state: &AppState,
    client: Option<std::net::IpAddr>,
    session: &Session,
    typed: &str,
) -> Result<ControlFlow<Response, StoredTotp>, Failure> {
    let Some(totp) = state.store.totp().await.map_err(internal)? else {
        return Ok(ControlFlow::Break(Redirect::to("/account").into_response()));
    };
    let attempt = match state.limiter.attempt(client, Instant::now()) {
        Ok(attempt) => attempt,
        Err(wait) => {
            let flash = Flash::new(FlashKind::Error, "Too many wrong codes. Try again later.");
            let page = account(state, session, Some(&flash)).await?;
            return Ok(ControlFlow::Break(too_many_failures(wait, page)));
        }
    };
    if let Verdict::Refused(message) = check(&state.store, &totp, typed, state.clock.now()).await? {
        attempt.fail();
        return refused(state, session, message).await.map(ControlFlow::Break);
    }
    attempt.succeed();
    Ok(ControlFlow::Continue(totp))
}

async fn disable(
    State(state): State<AppState>,
    ClientIp(client): ClientIp,
    session: Session,
    Form(form): Form<CodeForm>,
) -> Result<Response, Failure> {
    let totp = match verified_totp(&state, client, &session, &form.code).await? {
        ControlFlow::Continue(totp) => totp,
        ControlFlow::Break(response) => return Ok(response),
    };
    // Only the key the code was checked against: another session may have replaced it.
    state.store.disable_totp_key(totp.secret.expose()).await.map_err(internal)?;
    Ok(Redirect::to("/account").into_response())
}

async fn regenerate(
    State(state): State<AppState>,
    ClientIp(client): ClientIp,
    session: Session,
    Form(form): Form<CodeForm>,
) -> Result<Response, Failure> {
    let totp = match verified_totp(&state, client, &session, &form.code).await? {
        ControlFlow::Continue(totp) => totp,
        ControlFlow::Break(response) => return Ok(response),
    };
    let codes = totp::recovery_codes().map_err(internal)?;
    let hashes: Vec<String> = codes.iter().map(|code| totp::recovery_hash(code)).collect();
    // Only for the key checked: if another session replaced it, these codes were never stored.
    if !state.store.replace_recovery_codes(totp.secret.expose(), &hashes).await.map_err(internal)? {
        return Ok(Redirect::to("/account").into_response());
    }
    Ok(views::no_store(views::account::recovery_codes(&codes)))
}
