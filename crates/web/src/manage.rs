//! Adding, editing, pausing, resuming and deleting monitors from the UI.
//!
//! Only [`Source::Ui`] monitors change here; a file monitor is edited in
//! `valycheck.toml` and changes to it are refused with `403`, except deleting
//! one that has left the config. Each change is stored, then handed to the
//! scheduler through [`MonitorControl`].

pub(crate) mod form;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use data_encoding::HEXLOWER;
use maud::Markup;
use serde::Deserialize;
use valycheck_core::{Check, Health, Monitor, MonitorId, Source};

use self::form::{AssertionRow, FormError, Kind, MonitorForm};
use crate::control::SchedulerStopped;
use crate::views::monitor_form::{self, Edit, PushUrl, monitor_path};
use crate::views::{self, Flash, FlashKind};
use crate::{AppState, MonitorControl};

const ID_BYTES: usize = 8;
const TOKEN_BYTES: usize = 32;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/monitors/new", get(new_page).post(create))
        .route(monitor_form::ASSERTION_ROW_PATH, get(assertion_row))
        .route("/monitors/{id}/edit", get(edit_page).post(update))
        .route("/monitors/{id}/pause", post(pause))
        .route("/monitors/{id}/resume", post(resume))
        .route("/monitors/{id}/delete", post(delete))
}

#[derive(Debug)]
enum Failure {
    NotFound,
    FromFile(&'static str),
    /// The store or the random source failed; the cause is logged.
    Internal((StatusCode, Markup)),
    Stopped,
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        match self {
            Self::NotFound => views::error_page(StatusCode::NOT_FOUND, "There is no such monitor."),
            Self::FromFile(reason) => views::error_page(StatusCode::FORBIDDEN, reason),
            Self::Internal(answer) => answer,
            Self::Stopped => views::error_page(
                StatusCode::SERVICE_UNAVAILABLE,
                "The change is saved, but the scheduler is not running; it applies when \
                 valycheck next starts.",
            ),
        }
        .into_response()
    }
}

/// [`Failure::Internal`]; the cause is logged, not shown.
fn internal<E: std::fmt::Display>(cause: E) -> Failure {
    Failure::Internal(views::internal("monitor management failed", cause))
}

impl From<SchedulerStopped> for Failure {
    fn from(_: SchedulerStopped) -> Self {
        Self::Stopped
    }
}

const EDIT_FILE: &str = "This monitor is managed by valycheck.toml: change it there and reload.";
const PAUSE_FILE: &str =
    "Monitors from valycheck.toml cannot be paused here: remove them from the file instead.";
const DELETE_FILE: &str =
    "This monitor is still in valycheck.toml: remove it from the file before deleting it.";

fn random_hex(bytes: usize) -> Result<String, Failure> {
    let mut buf = vec![0_u8; bytes];
    getrandom::fill(&mut buf).map_err(internal)?;
    Ok(HEXLOWER.encode(&buf))
}

/// See other: a `303` for a browser, or `HX-Redirect` for htmx, which
/// would otherwise swap the target page into the element that asked.
fn redirect(headers: &HeaderMap, to: &str) -> Response {
    if headers.get("hx-request").is_some_and(|v| v == "true") {
        (StatusCode::OK, [("hx-redirect", to)]).into_response()
    } else {
        Redirect::to(to).into_response()
    }
}

/// `422` with `page`. Never stored: the form holds credentials as typed.
fn invalid(page: Markup) -> Response {
    views::no_store((StatusCode::UNPROCESSABLE_ENTITY, page))
}

fn error_flash(error: &FormError) -> Flash {
    Flash::new(FlashKind::Error, error.0.clone())
}

async fn load(state: &AppState, id: &MonitorId) -> Result<Monitor, Failure> {
    state.store.monitor(id).await.map_err(internal)?.ok_or(Failure::NotFound)
}

async fn is_paused(state: &AppState, id: &MonitorId) -> Result<bool, Failure> {
    Ok(state.store.state(id).await.map_err(internal)? == Some(Health::Paused))
}

async fn check_name_free(
    state: &AppState,
    monitor: &Monitor,
) -> Result<Option<FormError>, Failure> {
    let monitors = state.store.monitors().await.map_err(internal)?;
    let taken = monitors.iter().any(|m| m.name() == monitor.name() && m.id != monitor.id);
    Ok(taken.then(|| name_taken(monitor.name())))
}

fn name_taken(name: &str) -> FormError {
    FormError(format!("Name: another monitor is called `{name}`."))
}

/// The name error when another monitor took the name since it was checked
/// (two changes raced), else [`Failure::Internal`].
fn store_failed(cause: valycheck_store::Error) -> Result<FormError, Failure> {
    match cause {
        valycheck_store::Error::NameTaken(name) => Ok(name_taken(&name)),
        cause => Err(internal(cause)),
    }
}

fn control(state: &AppState) -> Option<&dyn MonitorControl> {
    state.control.as_deref()
}

fn push_url(state: &AppState, monitor: &Monitor) -> Option<PushUrl> {
    let Check::Push(push) = &monitor.check else { return None };
    let path = format!("/push/{}", push.token());
    Some(match &state.base_url {
        Some(base) => PushUrl { url: format!("{}{path}", base.as_str()), absolute: true },
        None => PushUrl { url: path, absolute: false },
    })
}

#[derive(Deserialize)]
struct NewQuery {
    kind: Option<String>,
}

async fn new_page(Query(query): Query<NewQuery>) -> Markup {
    let kind = query.kind.as_deref().and_then(Kind::parse).unwrap_or_default();
    monitor_form::new_page(&MonitorForm::new(kind), None)
}

async fn assertion_row() -> Markup {
    monitor_form::assertion_row(&AssertionRow::default())
}

async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Result<Response, Failure> {
    let form = match MonitorForm::from_pairs(pairs) {
        Ok(form) => form,
        Err(e) => {
            return Ok(invalid(monitor_form::new_page(
                &MonitorForm::default(),
                Some(&error_flash(&e)),
            )));
        }
    };
    let id = MonitorId::new(format!("ui-{}", random_hex(ID_BYTES)?));
    let token = if form.kind == Kind::Push { random_hex(TOKEN_BYTES)? } else { String::new() };
    let parsed = match form.parse(id, token) {
        Ok(monitor) => check_name_free(&state, &monitor).await?.map_or(Ok(monitor), Err),
        Err(e) => Err(e),
    };
    let monitor = match parsed {
        Ok(monitor) => monitor,
        Err(e) => return Ok(invalid(monitor_form::new_page(&form, Some(&error_flash(&e))))),
    };
    if let Err(cause) = state.store.insert_monitor(&monitor).await {
        let error = store_failed(cause)?;
        return Ok(invalid(monitor_form::new_page(&form, Some(&error_flash(&error)))));
    }
    let path = format!("{}/edit", monitor_path(&monitor.id));
    if let Some(control) = control(&state) {
        control.add(monitor).await?;
    }
    Ok(redirect(&headers, &path))
}

/// `GET /monitors/{id}/edit`. Never stored: it shows credentials and the push
/// token in the clear.
async fn edit_page(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, Failure> {
    let id = MonitorId::new(id);
    let monitor = load(&state, &id).await?;
    let paused = is_paused(&state, &id).await?;
    let form = MonitorForm::from_monitor(&monitor);
    let edit = Edit {
        id: &id,
        form: &form,
        source: monitor.source,
        paused,
        push_url: push_url(&state, &monitor),
    };
    Ok(views::no_store(monitor_form::edit_page(&edit, None)))
}

async fn update(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Result<Response, Failure> {
    let id = MonitorId::new(id);
    let stored = load(&state, &id).await?;
    if stored.source == Source::File {
        return Err(Failure::FromFile(EDIT_FILE));
    }
    let paused = is_paused(&state, &id).await?;
    let show_again = |form: &MonitorForm, error: &FormError| {
        let push_url = push_url(&state, &stored);
        let edit = Edit { id: &id, form, source: stored.source, paused, push_url };
        invalid(monitor_form::edit_page(&edit, Some(&error_flash(error))))
    };
    let form = match MonitorForm::from_pairs(pairs) {
        Ok(form) => form,
        Err(e) => return Ok(show_again(&MonitorForm::from_monitor(&stored), &e)),
    };
    let token = match &stored.check {
        Check::Push(push) => push.token().to_owned(),
        _ if form.kind == Kind::Push => random_hex(TOKEN_BYTES)?,
        _ => String::new(),
    };
    let parsed = match form.parse(id.clone(), token) {
        Ok(monitor) => check_name_free(&state, &monitor).await?.map_or(Ok(monitor), Err),
        Err(e) => Err(e),
    };
    let monitor = match parsed {
        Ok(monitor) => monitor,
        Err(e) => return Ok(show_again(&form, &e)),
    };
    match state.store.update_monitor(&monitor).await {
        Ok(true) => {}
        Ok(false) => return Err(Failure::NotFound),
        Err(cause) => return Ok(show_again(&form, &store_failed(cause)?)),
    }
    if let Some(control) = control(&state) {
        control.restart(id.clone()).await?;
    }
    Ok(redirect(&headers, &format!("{}/edit", monitor_path(&id))))
}

/// Sets a UI monitor's health and restarts it.
///
/// The health is stored now, so it shows and holds with the scheduler stopped,
/// and again by the scheduler: for a pause once the running task stops (a late
/// beat would overwrite it), for a resume after any pause queued before it.
async fn set_health(
    state: &AppState,
    id: String,
    headers: &HeaderMap,
    health: Health,
) -> Result<Response, Failure> {
    let id = MonitorId::new(id);
    if load(state, &id).await?.source == Source::File {
        return Err(Failure::FromFile(PAUSE_FILE));
    }
    state.store.set_state(&id, health).await.map_err(internal)?;
    if let Some(control) = control(state) {
        if health == Health::Paused {
            control.pause(id.clone()).await?;
        } else {
            control.resume(id.clone()).await?;
        }
    }
    Ok(redirect(headers, &format!("{}/edit", monitor_path(&id))))
}

async fn pause(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Response, Failure> {
    set_health(&state, id, &headers, Health::Paused).await
}

async fn resume(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Response, Failure> {
    let monitor_id = MonitorId::new(id.clone());
    if load(&state, &monitor_id).await?.source == Source::Ui
        && !is_paused(&state, &monitor_id).await?
    {
        // Not paused: nothing to resume, and its health stays as it is.
        return Ok(redirect(&headers, &format!("{}/edit", monitor_path(&monitor_id))));
    }
    set_health(&state, id, &headers, Health::Up).await
}

/// Only the monitor's source is read, so one that no longer loads can be
/// deleted too.
async fn delete(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Response, Failure> {
    let id = MonitorId::new(id);
    let from_file =
        state.store.monitor_from_file(&id).await.map_err(internal)?.ok_or(Failure::NotFound)?;
    if from_file && !is_paused(&state, &id).await? {
        return Err(Failure::FromFile(DELETE_FILE));
    }
    // Stopped first, so no beat of a running task lands after the delete. A
    // stopped scheduler runs no task, so the delete still goes ahead.
    let stopped_by = match control(&state) {
        Some(control) => match control.remove(id.clone()).await {
            Ok(()) => Some(control),
            Err(SchedulerStopped) => None,
        },
        None => None,
    };
    if let Err(e) = state.store.delete_monitor(&id).await {
        // Still stored, so it must still run: start it again from what is
        // stored rather than leave it listed with no check behind it.
        if let Some(control) = stopped_by
            && control.restart(id.clone()).await.is_err()
        {
            tracing::warn!(monitor = %id, "the scheduler stopped; the monitor was not restarted");
        }
        return Err(internal(e));
    }
    Ok(redirect(&headers, "/"))
}

#[cfg(test)]
mod tests;
