//! The maintenance page: `GET /maintenance` lists the windows from
//! `valycheck.toml` (read-only) and those added here, `POST /maintenance`
//! adds a one-off window and `POST /maintenance/{id}/delete` deletes one.
//!
//! Recurring windows are declared in `valycheck.toml` only. The web cannot
//! name the binary's maintenance state, so [`MaintenanceControl`] reaches
//! it: the file's windows to list, and a refresh after each change to the
//! stored ones.

use std::fmt;
use std::pin::Pin;

use axum::Router;
use axum::extract::{Form, Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use serde::Deserialize;
use valycheck_notify::{Matcher, Window, Windows};
use valycheck_store::StoredWindow;

use crate::views::maintenance as view;
use crate::views::{self, Flash, FlashKind};
use crate::{AppState, ControlError};

/// Where the page lives.
pub(crate) const PATH: &str = "/maintenance";

/// What a [`MaintenanceControl`] call returns: boxed, so the trait can be
/// used as `dyn MaintenanceControl`.
pub type MaintenanceFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The binary's maintenance windows, as the web sees them.
pub trait MaintenanceControl: fmt::Debug + Send + Sync + 'static {
    /// The windows from `valycheck.toml`, as running now.
    fn file_windows(&self) -> MaintenanceFuture<'_, Windows>;
    /// Re-reads the stored windows, after the web changed them.
    ///
    /// # Errors
    ///
    /// Why they could not be re-read: the change is stored but not in
    /// force.
    fn refresh(&self) -> MaintenanceFuture<'_, Result<(), ControlError>>;
}

/// The maintenance routes.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(PATH, get(page).post(create))
        .route("/maintenance/{id}/delete", post(delete))
}

/// The add form as posted: local times in a time zone, matchers one per
/// line.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub(crate) struct WindowForm {
    pub name: String,
    pub matchers: String,
    /// `YYYY-MM-DDTHH:MM`, as a `datetime-local` input sends it.
    pub start: String,
    pub end: String,
    /// An IANA time zone name; UTC when blank.
    pub timezone: String,
}

impl WindowForm {
    /// The window the form describes, and how it is stored.
    fn parse(&self) -> Result<(Window, StoredWindow), String> {
        let matchers = self
            .matchers
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::parse)
            .collect::<Result<Vec<Matcher>, _>>()
            .map_err(|e| e.to_string())?;
        let zone = match self.timezone.trim() {
            "" => "UTC",
            zone => zone,
        };
        let tz = TimeZone::get(zone).map_err(|_| format!("Time zone: `{zone}` is unknown."))?;
        let instant = |label: &str, text: &str| -> Result<Timestamp, String> {
            let local: DateTime = text.trim().parse().map_err(|_| {
                format!("{label}: expected a date and time such as 2026-12-01T02:00.")
            })?;
            let zoned = local.to_zoned_datetime(tz.clone()).map_err(|e| format!("{label}: {e}"))?;
            Ok(zoned.timestamp())
        };
        let start = instant("Start", &self.start)?;
        let end = instant("End", &self.end)?;
        let stored = StoredWindow {
            name: self.name.trim().to_owned(),
            matchers: matchers.iter().map(ToString::to_string).collect(),
            starts_at: start,
            ends_at: end,
        };
        let window = Window::once(&self.name, matchers, start, end).map_err(|e| e.to_string())?;
        Ok((window, stored))
    }
}

/// The store failed; the cause may name database internals, so it is
/// logged, not shown.
fn internal(cause: impl fmt::Display) -> Response {
    tracing::error!(error = %cause, "maintenance page failed");
    views::error_page(StatusCode::INTERNAL_SERVER_ERROR, "Something went wrong on our side.")
        .into_response()
}

/// The page with `form` and `flash`, answered with `status`.
async fn render(
    state: &AppState,
    form: &WindowForm,
    flash: Option<&Flash>,
    status: StatusCode,
) -> Response {
    let stored = match state.store.windows().await {
        Ok(stored) => stored,
        Err(e) => return internal(e),
    };
    let file = match &state.maintenance {
        Some(control) => control.file_windows().await,
        None => Windows::default(),
    };
    let page = view::Page { file: &file, stored: &stored, form, now: Timestamp::now() };
    (status, view::page(&page, flash)).into_response()
}

/// `GET /maintenance`.
async fn page(State(state): State<AppState>) -> Response {
    let form = WindowForm { timezone: "UTC".to_owned(), ..WindowForm::default() };
    render(&state, &form, None, StatusCode::OK).await
}

/// `POST /maintenance`: stores a one-off window and applies it.
async fn create(State(state): State<AppState>, Form(form): Form<WindowForm>) -> Response {
    let stored = match form.parse() {
        Ok((_, stored)) => stored,
        Err(e) => {
            let flash = Flash::new(FlashKind::Error, e);
            return render(&state, &form, Some(&flash), StatusCode::UNPROCESSABLE_ENTITY).await;
        }
    };
    if let Err(e) = state.store.insert_window(&stored).await {
        return internal(e);
    }
    refresh(&state).await
}

/// `POST /maintenance/{id}/delete`: deletes a stored window and applies
/// that.
async fn delete(State(state): State<AppState>, Path(id): Path<i64>) -> Response {
    match state.store.delete_window(id).await {
        Ok(true) => {}
        Ok(false) => {
            return views::error_page(
                StatusCode::NOT_FOUND,
                "There is no such maintenance window.",
            )
            .into_response();
        }
        Err(e) => return internal(e),
    }
    refresh(&state).await
}

/// Has the binary re-read the stored windows, then shows the page again;
/// without a control they apply when valycheck next starts. When the binary
/// cannot re-read them the change is stored but not in force, and the page
/// says so.
async fn refresh(state: &AppState) -> Response {
    let Some(control) = &state.maintenance else {
        return Redirect::to(PATH).into_response();
    };
    match control.refresh().await {
        Ok(()) => Redirect::to(PATH).into_response(),
        Err(e) => {
            tracing::error!(error = %e, "cannot apply the maintenance windows");
            let flash = Flash::new(
                FlashKind::Error,
                "The change is saved but not yet in effect: the maintenance windows could not \
                 be re-read. It takes effect with the next change or restart.",
            );
            let form = WindowForm { timezone: "UTC".to_owned(), ..WindowForm::default() };
            render(state, &form, Some(&flash), StatusCode::INTERNAL_SERVER_ERROR).await
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::body::{Body, to_bytes};
    use axum::http::{Request, header};
    use tower::ServiceExt;

    use super::*;
    use crate::test_support::state;

    /// A control with one recurring file window, counting refreshes, which
    /// fail when `failing`.
    #[derive(Debug, Default)]
    struct Fake {
        refreshes: AtomicUsize,
        failing: bool,
    }

    impl MaintenanceControl for Fake {
        fn file_windows(&self) -> MaintenanceFuture<'_, Windows> {
            let window: Window = toml::from_str(
                "name = \"nightly\"\nmatchers = [\"env = prod\"]\n\
                 recurring = { at = \"02:00\", duration = \"1h\", timezone = \"Europe/Lisbon\" }",
            )
            .unwrap();
            Box::pin(async move { std::iter::once(window).collect() })
        }

        fn refresh(&self) -> MaintenanceFuture<'_, Result<(), ControlError>> {
            self.refreshes.fetch_add(1, Ordering::SeqCst);
            let result = if self.failing { Err("database is locked".into()) } else { Ok(()) };
            Box::pin(async move { result })
        }
    }

    async fn send(state: AppState, request: Request<Body>) -> (StatusCode, String) {
        let response = routes().with_state(state).oneshot(request).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, String::from_utf8(body.to_vec()).unwrap())
    }

    fn post(uri: &str, form: &str) -> Request<Body> {
        Request::post(uri)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(form.to_owned()))
            .unwrap()
    }

    #[tokio::test]
    async fn a_one_off_window_is_added_listed_and_deleted() {
        let (state, _dir) = state().await;
        let fake = Arc::new(Fake::default());
        let state = state.with_maintenance(fake.clone());

        let (status, html) =
            send(state.clone(), Request::get(PATH).body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::OK);
        assert!(html.contains("nightly") && html.contains("env=&quot;prod&quot;"), "{html}");
        assert!(html.contains("every day at 02:00 for 1h (Europe/Lisbon)"), "{html}");

        let form = "name=db+upgrade&matchers=team+%3D+db%0D%0Aenv%3Dprod\
                    &start=2026-07-01T02%3A00&end=2026-07-01T04%3A00&timezone=Europe%2FLisbon";
        let (status, _) = send(state.clone(), post(PATH, form)).await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert_eq!(fake.refreshes.load(Ordering::SeqCst), 1);
        let stored = state.store.windows().await.unwrap();
        let [(id, window)] = stored.as_slice() else { panic!("{stored:?}") };
        // Lisbon is UTC+1 in July.
        assert_eq!(window.starts_at, "2026-07-01T01:00:00Z".parse::<Timestamp>().unwrap());
        assert_eq!(window.ends_at, "2026-07-01T03:00:00Z".parse::<Timestamp>().unwrap());
        assert_eq!(window.matchers, [r#"team="db""#, r#"env="prod""#]);

        let (_, html) = send(state.clone(), Request::get(PATH).body(Body::empty()).unwrap()).await;
        assert!(html.contains("db upgrade") && html.contains("2026-07-01 01:00 UTC"), "{html}");
        let delete = format!("/maintenance/{id}/delete");
        assert_eq!(send(state.clone(), post(&delete, "")).await.0, StatusCode::SEE_OTHER);
        assert_eq!(fake.refreshes.load(Ordering::SeqCst), 2);
        assert_eq!(state.store.windows().await.unwrap(), []);
        assert_eq!(send(state, post(&delete, "")).await.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn a_change_not_applied_is_stored_and_reported() {
        let (state, _dir) = state().await;
        let state = state.with_maintenance(Arc::new(Fake { failing: true, ..Fake::default() }));
        let form = "name=x&start=2026-07-01T00%3A00&end=2026-07-01T02%3A00";
        let (status, html) = send(state.clone(), post(PATH, form)).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(html.contains("saved but not yet in effect"), "{html}");
        assert!(!html.contains("database is locked"), "{html}");
        let [(id, _)] = state.store.windows().await.unwrap()[..] else { panic!() };
        let delete = format!("/maintenance/{id}/delete");
        let (status, html) = send(state.clone(), post(&delete, "")).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(html.contains("saved but not yet in effect"), "{html}");
        assert_eq!(state.store.windows().await.unwrap(), []);
    }

    #[tokio::test]
    async fn an_invalid_window_shows_the_form_again_with_the_error() {
        let (state, _dir) = state().await;
        for (form, needle) in [
            ("name=x&start=2026-07-01T04%3A00&end=2026-07-01T02%3A00", "before it starts"),
            ("name=x&start=tomorrow&end=2026-07-01T02%3A00", "Start: expected"),
            ("name=x&start=2026-07-01T00%3A00&end=2026-07-01T02%3A00&timezone=Nowhere", "Nowhere"),
            ("name=x&matchers=a%3D~b&start=2026-07-01T00%3A00&end=2026-07-01T02%3A00", "regular"),
            ("name=+&start=2026-07-01T00%3A00&end=2026-07-01T02%3A00", "needs a name"),
        ] {
            let (status, html) = send(state.clone(), post(PATH, form)).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{form}");
            assert!(html.contains(needle), "{form}: {html}");
        }
        assert_eq!(state.store.windows().await.unwrap(), []);
    }
}
