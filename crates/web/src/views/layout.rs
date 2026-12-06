//! The base layout every page renders into: head, navigation, flash slot.
//!
//! Every page loads the theme script, which runs before the page paints,
//! then the stylesheets: Basecoat's components and valycheck's own. The
//! pages with navigation also load htmx and its SSE extension; a page opts
//! into live updates with `hx-ext="sse"` and `sse-connect`.

use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use maud::{DOCTYPE, Markup, html};

use crate::assets;

/// How a flash message reads: its colour and how urgently a screen reader
/// announces it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlashKind {
    /// An action succeeded.
    Success,
    /// An action failed.
    Error,
}

impl FlashKind {
    const fn class(self) -> &'static str {
        match self {
            Self::Success => "alert",
            Self::Error => "alert alert-error",
        }
    }

    /// The Basecoat variant of the alert; the default for a success.
    const fn variant(self) -> Option<&'static str> {
        match self {
            Self::Success => None,
            Self::Error => Some("destructive"),
        }
    }

    /// Errors interrupt (`alert`); the rest wait their turn (`status`).
    const fn role(self) -> &'static str {
        match self {
            Self::Error => "alert",
            Self::Success => "status",
        }
    }
}

/// A one-off message shown above the page content, such as "Monitor saved".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Flash {
    /// How the message reads.
    pub kind: FlashKind,
    /// The text, escaped when rendered.
    pub message: String,
}

impl Flash {
    /// A flash of `kind` saying `message`.
    pub fn new(kind: FlashKind, message: impl Into<String>) -> Self {
        Self { kind, message: message.into() }
    }
}

/// What every page's head loads before anything else: the theme script,
/// which must run before the page paints, then the stylesheets in cascade
/// order (Basecoat's, then valycheck's, which overrides them).
pub(crate) fn head_assets() -> Markup {
    html! {
        script src=(assets::url(assets::THEME_JS)) {}
        @for stylesheet in assets::STYLESHEETS {
            link rel="stylesheet" href=(assets::url(stylesheet));
        }
    }
}

/// `message` as an alert of `kind`: a flash, or the result of a test send.
pub(crate) fn alert(kind: FlashKind, message: &str) -> Markup {
    html! {
        div class=(kind.class()) data-variant=[kind.variant()] role=(kind.role()) {
            strong { (message) }
        }
    }
}

/// Renders a full page: `content` inside the base layout, titled `title`.
///
/// The `#flash` container is always present, so an htmx response can fill it
/// out of band (`hx-swap-oob`) even when the page was rendered without one.
#[must_use]
pub fn page(title: &str, flash: Option<&Flash>, content: &Markup) -> Markup {
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                title { (title) " · valycheck" }
                // No inline <style> from htmx: the content security policy
                // allows styles from the stylesheet only.
                meta name="htmx-config" content=r#"{"includeIndicatorStyles":false}"#;
                (head_assets())
                script src=(assets::url(assets::HTMX)) defer {}
                script src=(assets::url(assets::HTMX_SSE)) defer {}
            }
            body {
                header.site-header { (nav()) }
                main {
                    div #flash {
                        @if let Some(flash) = flash {
                            (alert(flash.kind, &flash.message))
                        }
                    }
                    (content)
                }
            }
        }
    }
}

/// A page answered with `Cache-Control: no-store`: one that shows a
/// credential in the clear, such as a new API token or new recovery codes,
/// so the browser keeps no copy of it in its history or its back-forward
/// cache.
pub(crate) fn no_store(page: impl IntoResponse) -> Response {
    let mut response = page.into_response();
    response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn nav() -> Markup {
    html! {
        nav aria-label="Main" {
            a.brand href="/" { "valycheck" }
            ul {
                li { a href="/" { "Monitors" } }
                li { a href="/alerts" { "Alerts" } }
                li { a href="/maintenance" { "Maintenance" } }
                li { a href="/tokens" { "API tokens" } }
                li { a href="/account" { "Account" } }
            }
            // Which icon shows is the stylesheet's decision: the sun in the
            // dark theme, the moon in the light one.
            button.btn.theme-toggle type="button" data-variant="outline" data-size="icon"
                aria-label="Dark theme on or off" {
                span.icon-sun {
                    svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"
                        stroke="currentColor" stroke-width="2" stroke-linecap="round"
                        stroke-linejoin="round" aria-hidden="true" {
                        circle cx="12" cy="12" r="4" {}
                        path d="M12 2v3M12 19v3M2 12h3M19 12h3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M4.9 19.1L7 17M17 7l2.1-2.1" {}
                    }
                }
                span.icon-moon {
                    svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"
                        stroke="currentColor" stroke-width="2" stroke-linecap="round"
                        stroke-linejoin="round" aria-hidden="true" {
                        path d="M20.5 14.5A8.5 8.5 0 0 1 9.5 3.5a8.5 8.5 0 1 0 11 11Z" {}
                    }
                }
            }
            // A plain form: the browser sends a same-origin `Origin`, which
            // passes the CSRF check.
            form.logout method="post" action="/logout" {
                button.btn type="submit" data-variant="outline" { "Log out" }
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use axum::http::{StatusCode, header};
    use maud::html;

    use super::{Flash, FlashKind, no_store, page};
    use crate::assets::{self, HTMX, HTMX_SSE, STYLESHEETS, THEME_JS};

    /// The page as reviewable text: one tag per line, and the asset versions
    /// masked so an asset edit does not churn a snapshot.
    pub(crate) fn reviewable(html: String) -> String {
        let names = [THEME_JS, HTMX, HTMX_SSE].into_iter().chain(STYLESHEETS);
        let html = names.fold(html, |html, name| {
            html.replace(&assets::url(name), &format!("/assets/{name}?v=[version]"))
        });
        html.replace("><", ">\n<")
    }

    /// The snapshot pins the head: the theme script first, so it runs before
    /// the page paints, and not deferred; then the stylesheets in cascade
    /// order, Basecoat's before valycheck's.
    #[test]
    fn layout_without_flash() {
        let html = page("Monitors", None, &html! { p { "Body & <text>" } }).into_string();
        insta::assert_snapshot!(reviewable(html));
    }

    #[test]
    fn layout_with_error_flash() {
        let flash = Flash::new(FlashKind::Error, "Could not save <monitor>");
        let html = page("Monitors", Some(&flash), &html! { p { "Body & <text>" } }).into_string();
        insta::assert_snapshot!(reviewable(html));
    }

    #[test]
    fn flash_kinds_have_distinct_classes() {
        let kinds = [FlashKind::Success, FlashKind::Error];
        for kind in kinds {
            let html = page("t", Some(&Flash::new(kind, "m")), &html! {}).into_string();
            assert!(html.contains(kind.class()), "{html}");
        }
        assert_eq!(FlashKind::Success.role(), "status");
        assert_eq!(FlashKind::Error.role(), "alert");
    }

    #[test]
    fn a_page_that_must_not_be_stored_says_so_in_its_headers() {
        let content = html! { p { "Recovery codes" } };
        let response = no_store((StatusCode::OK, page("Recovery codes", None, &content)));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        assert_eq!(response.headers().get_all(header::CACHE_CONTROL).iter().count(), 1);
    }
}
