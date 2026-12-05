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

use axum::http::StatusCode;
use maud::{Markup, html};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

pub(crate) use layout::{Flash, FlashKind, page};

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

/// The router's fallback: `404 Not Found` as an error page.
pub(crate) async fn not_found() -> (StatusCode, Markup) {
    error_page(StatusCode::NOT_FOUND, "There is no page at this address.")
}

#[cfg(test)]
mod tests {
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode, header};
    use tower::ServiceExt;

    use crate::router;
    use crate::test_support::state;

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
}
