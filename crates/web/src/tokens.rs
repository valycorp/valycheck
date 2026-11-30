//! API tokens: the page that creates and revokes them, and the bearer
//! check the JSON API and the metrics endpoints use.
//!
//! - `GET /tokens` lists the tokens (name, scopes, created, last used) with
//!   the form that makes one; `POST /tokens` makes one and shows it once;
//!   `POST /tokens/{id}/revoke` deletes one. They need the admin's session.
//! - A token is `vct_` and 64 hex digits (32 random bytes). Only its
//!   SHA-256 is stored, and a presented token is found by that hash: the
//!   token is high-entropy, so a fast hash is enough and no argon2 runs per
//!   request.
//! - [`authorize`] checks `Authorization: Bearer <token>` against the stored
//!   tokens and a [`Scope`], and records the token's last use.

use std::fmt::{self, Write as _};

use axum::Router;
use axum::extract::{Form, Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use jiff::Timestamp;
use sha2::{Digest, Sha256};
use valycheck_store::{ApiToken, NewToken, Scope, Store};

use crate::AppState;
use crate::views::tokens as view;
use crate::views::{self, Flash, FlashKind};

/// Where the page lives.
pub(crate) const PATH: &str = "/tokens";
/// What every token starts with, so a leaked one is recognisable.
const PREFIX: &str = "vct_";
/// Random bytes in a token.
const TOKEN_BYTES: usize = 32;
/// The longest token name, in characters.
const MAX_NAME_CHARS: usize = 64;

/// A token in the clear, as shown once after it is made. Its `Debug` hides
/// it.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Plain(String);

impl Plain {
    /// A fresh random token.
    fn generate() -> Result<Self, getrandom::Error> {
        let mut bytes = [0_u8; TOKEN_BYTES];
        getrandom::fill(&mut bytes)?;
        Ok(Self(format!("{PREFIX}{}", hex(&bytes))))
    }

    /// The token, to show it.
    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Plain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Plain([redacted])")
    }
}

/// `bytes` as lowercase hex.
fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// What the store keeps of `token`: its SHA-256, as lowercase hex.
pub(crate) fn hash(token: &str) -> String {
    hex(&Sha256::digest(token.as_bytes()))
}

/// Whether `token` looks like one valycheck makes, so a stray value costs
/// no query.
fn well_formed(token: &str) -> bool {
    token.strip_prefix(PREFIX).is_some_and(|rest| {
        rest.len() == TOKEN_BYTES.saturating_mul(2)
            && rest.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    })
}

/// The token of an `Authorization: Bearer <token>` header, if there is
/// one. The scheme is matched without regard to case.
pub(crate) fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
        .map(|(_, token)| token.trim())
}

/// Why a bearer token was not accepted.
#[derive(Debug)]
pub(crate) enum Denied {
    /// No token, or not a stored one.
    Unauthenticated,
    /// A stored token without the scope.
    Forbidden,
    /// The store failed.
    Store(valycheck_store::Error),
}

impl From<valycheck_store::Error> for Denied {
    fn from(e: valycheck_store::Error) -> Self {
        Self::Store(e)
    }
}

/// The stored token `given` is, when it may be used for `scope`; its last
/// use becomes now.
///
/// # Errors
///
/// [`Denied`] says why not.
pub(crate) async fn authorize(
    store: &Store,
    given: Option<&str>,
    scope: Scope,
) -> Result<ApiToken, Denied> {
    let given = given.filter(|token| well_formed(token)).ok_or(Denied::Unauthenticated)?;
    let token = store.token_by_hash(&hash(given)).await?.ok_or(Denied::Unauthenticated)?;
    if !token.allows(scope) {
        return Err(Denied::Forbidden);
    }
    store.touch_token(token.id, Timestamp::now()).await?;
    Ok(token)
}

/// The token routes.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(PATH, get(page).post(create)).route("/tokens/{id}/revoke", post(revoke))
}

/// The create form as posted: `name`, and a `scope` per ticked box.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct TokenForm {
    pub name: String,
    pub scopes: Vec<Scope>,
}

impl TokenForm {
    fn from_pairs(pairs: Vec<(String, String)>) -> Result<Self, String> {
        let mut form = Self::default();
        for (key, value) in pairs {
            match key.as_str() {
                "name" => form.name = value,
                "scope" => {
                    let scope = value.parse::<Scope>().map_err(|e| e.to_string())?;
                    if !form.scopes.contains(&scope) {
                        form.scopes.push(scope);
                    }
                }
                _ => {}
            }
        }
        form.scopes.sort_unstable();
        Ok(form)
    }

    /// Checks the form: a name of 1 to 64 characters and a scope or more.
    fn check(&self) -> Result<(), &'static str> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Name the token, such as \"prometheus\" or \"ci\".");
        }
        if name.chars().count() > MAX_NAME_CHARS {
            return Err("The name is too long: 64 characters at most.");
        }
        if self.scopes.is_empty() {
            return Err("Pick at least one scope.");
        }
        Ok(())
    }
}

/// The store or the random source failed; the cause is logged, not shown.
fn internal(cause: impl fmt::Display) -> Response {
    tracing::error!("tokens page: {cause}");
    views::error_page(StatusCode::INTERNAL_SERVER_ERROR, "Something went wrong on our side.")
        .into_response()
}

/// The page, answered with `status`. It never goes to a cache: it may show a
/// token in the clear.
async fn render(state: &AppState, page: view::Page<'_>, status: StatusCode) -> Response {
    match state.store.tokens().await {
        Ok(tokens) => show(&tokens, &page, status),
        Err(e) => internal(e),
    }
}

/// The page over `tokens`, never cached: it may show a new token.
fn show(tokens: &[ApiToken], page: &view::Page<'_>, status: StatusCode) -> Response {
    let headers = [(header::CACHE_CONTROL, HeaderValue::from_static("no-store"))];
    (status, headers, view::page(tokens, page)).into_response()
}

/// `GET /tokens`.
async fn page(State(state): State<AppState>) -> Response {
    let form = TokenForm { scopes: vec![Scope::Read], ..TokenForm::default() };
    render(&state, view::Page { form: &form, flash: None, created: None }, StatusCode::OK).await
}

/// `POST /tokens`: makes a token, stores its hash and shows it once.
async fn create(
    State(state): State<AppState>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let form = match TokenForm::from_pairs(pairs) {
        Ok(form) => form,
        Err(e) => {
            let flash = Flash::new(FlashKind::Error, e);
            let page =
                view::Page { form: &TokenForm::default(), flash: Some(&flash), created: None };
            return render(&state, page, StatusCode::UNPROCESSABLE_ENTITY).await;
        }
    };
    if let Err(message) = form.check() {
        let flash = Flash::new(FlashKind::Error, message);
        let page = view::Page { form: &form, flash: Some(&flash), created: None };
        return render(&state, page, StatusCode::UNPROCESSABLE_ENTITY).await;
    }
    // Read before the insert: once the token is stored, nothing may fail
    // before it is shown, as it is shown only once.
    let mut tokens = match state.store.tokens().await {
        Ok(tokens) => tokens,
        Err(e) => return internal(e),
    };
    let plain = match Plain::generate() {
        Ok(plain) => plain,
        Err(e) => return internal(e),
    };
    let new = NewToken {
        name: form.name.trim().to_owned(),
        hash: hash(plain.expose()),
        scopes: form.scopes,
        created_at: Timestamp::now(),
    };
    let id = match state.store.insert_token(&new).await {
        Ok(id) => id,
        Err(e) => return internal(e),
    };
    let flash = Flash::new(
        FlashKind::Success,
        format!("Token \"{}\" created. Copy it now: it is not shown again.", new.name),
    );
    let blank = TokenForm { scopes: vec![Scope::Read], ..TokenForm::default() };
    let page = view::Page { form: &blank, flash: Some(&flash), created: Some(&plain) };
    let NewToken { name, scopes, created_at, .. } = new;
    tokens.insert(0, ApiToken { id, name, scopes, created_at, last_used_at: None });
    show(&tokens, &page, StatusCode::CREATED)
}

/// `POST /tokens/{id}/revoke`: deletes the token, which stops working at
/// once.
async fn revoke(State(state): State<AppState>, Path(id): Path<i64>) -> Response {
    match state.store.delete_token(id).await {
        Ok(true) => Redirect::to(PATH).into_response(),
        Ok(false) => {
            views::error_page(StatusCode::NOT_FOUND, "There is no such token.").into_response()
        }
        Err(e) => internal(e),
    }
}

/// Makes and stores a token named `name` with `scopes`; returns it in the
/// clear, and its id.
#[cfg(test)]
pub(crate) async fn issue(store: &Store, name: &str, scopes: &[Scope]) -> (String, i64) {
    let plain = Plain::generate().unwrap();
    let new = NewToken {
        name: name.to_owned(),
        hash: hash(plain.expose()),
        scopes: scopes.to_vec(),
        created_at: Timestamp::now(),
    };
    let id = store.insert_token(&new).await.unwrap();
    (plain.0, id)
}

#[cfg(test)]
mod tests;
