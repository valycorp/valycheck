//! Server-rendered HTML views, as maud functions over typed values.

pub(crate) mod account;
pub(crate) mod alerts;
pub(crate) mod auth;
pub(crate) mod badge;
pub(crate) mod charts;
pub(crate) mod layout;
pub(crate) mod maintenance;
pub(crate) mod monitor_detail;
pub(crate) mod monitor_form;
pub(crate) mod monitors;
pub(crate) mod status;
pub(crate) mod tokens;

use std::fmt;

use axum::http::StatusCode;
use jiff::Timestamp;
use maud::{Markup, html};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

pub(crate) use layout::{Flash, FlashKind, no_store, page};

/// What [`encode`] escapes: every byte but RFC 3986's unreserved ones
/// (ASCII letters, digits and `-._~`).
const NOT_UNRESERVED: &AsciiSet =
    &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');

/// `text` percent-encoded as one URL path segment or query value: its
/// UTF-8 bytes, every one but the unreserved ones as `%XX`.
pub(crate) fn encode(text: &str) -> String {
    utf8_percent_encode(text, NOT_UNRESERVED).to_string()
}

/// An error page: the status, a sentence for the reader, in the base layout.
///
/// Answered with `status` and an HTML body, so a browser shows a page instead
/// of a bare status line.
#[must_use]
pub(crate) fn error_page(status: StatusCode, message: &str) -> (StatusCode, Markup) {
    let reason = status.canonical_reason().unwrap_or("Error");
    let content = html! {
        section.error-page {
            p.status { (status.as_str()) }
            h1 { (reason) }
            p { (message) }
            p { a href="/" { "Back to the dashboard" } }
        }
    };
    (status, page(reason, None, &content))
}

/// A handler's store or system failure: `context` says which failed. The
/// cause is logged here, once, and never shown, as it may name database
/// internals; the answer is the `500` page.
pub(crate) fn internal(context: &str, cause: impl fmt::Display) -> (StatusCode, Markup) {
    tracing::error!(error = %cause, "{context}");
    error_page(StatusCode::INTERNAL_SERVER_ERROR, "Something went wrong on our side.")
}

/// `at` to the second, as `2026-12-02 10:30:15 UTC`.
pub(crate) fn format_time(at: Timestamp) -> String {
    at.strftime("%Y-%m-%d %H:%M:%S UTC").to_string()
}

/// `at` to the minute, as `2026-12-02 10:30 UTC`.
pub(crate) fn format_minute(at: Timestamp) -> String {
    at.strftime("%Y-%m-%d %H:%M UTC").to_string()
}

/// The router's fallback: `404 Not Found` as an error page.
pub(crate) async fn not_found() -> (StatusCode, Markup) {
    error_page(StatusCode::NOT_FOUND, "There is no page at this address.")
}

#[cfg(test)]
mod tests {
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode, header};
    use tower::ServiceExt;

    use super::{format_minute, format_time, internal};
    use crate::router;
    use crate::test_support::{capture_logs, state};

    #[tokio::test]
    async fn unknown_route_is_an_html_error_page() {
        // `/push/` is public, so a path under it that no route takes reaches
        // the fallback without a login.
        let (state, _dir) = state().await;
        let request = Request::get("/push/nope/nope").body(Body::empty()).unwrap();
        let response = router(state).oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "text/html; charset=utf-8"
        );
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let body = String::from_utf8(body.to_vec()).unwrap();
        assert!(body.starts_with("<!DOCTYPE html>"), "{body}");
        assert!(body.contains("<h1>Not Found</h1>"), "{body}");
    }

    #[test]
    fn times_show_the_minute_or_the_second_in_utc() {
        let at: jiff::Timestamp = "2026-12-02T10:30:15Z".parse().unwrap();
        assert_eq!(format_time(at), "2026-12-02 10:30:15 UTC");
        assert_eq!(format_minute(at), "2026-12-02 10:30 UTC");
    }

    #[test]
    fn an_internal_failure_is_logged_once_and_shows_no_cause() {
        let (_guard, logs) = capture_logs();
        let (status, body) = internal("cannot list monitors", "database is locked");
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        let logs = logs.text();
        let lines: Vec<&str> =
            logs.lines().filter(|line| line.contains("cannot list monitors")).collect();
        assert_eq!(lines.len(), 1, "{logs}");
        assert!(lines[0].contains("ERROR") && lines[0].contains("database is locked"), "{logs}");
        let body = body.into_string();
        assert!(body.contains("Something went wrong on our side."), "{body}");
        assert!(!body.contains("database is locked"), "{body}");
    }
}
