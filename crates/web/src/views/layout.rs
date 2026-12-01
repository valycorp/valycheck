//! The base layout every page renders into: head, navigation, flash slot.
//!
//! Every page loads htmx and its SSE extension; a page opts into live updates
//! with `hx-ext="sse"` and `sse-connect`.

use maud::{DOCTYPE, Markup, html};

use crate::assets;

/// How a flash message reads: its colour and how urgently a screen reader
/// announces it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlashKind {
    /// Neutral information.
    Info,
    /// An action succeeded.
    Success,
    /// An action failed.
    Error,
}

impl FlashKind {
    const fn class(self) -> &'static str {
        match self {
            Self::Info => "flash flash-info",
            Self::Success => "flash flash-success",
            Self::Error => "flash flash-error",
        }
    }

    /// Errors interrupt (`alert`); the rest wait their turn (`status`).
    const fn role(self) -> &'static str {
        match self {
            Self::Error => "alert",
            Self::Info | Self::Success => "status",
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
                link rel="stylesheet" href=(assets::url(assets::STYLESHEET));
                script src=(assets::url(assets::HTMX)) defer {}
                script src=(assets::url(assets::HTMX_SSE)) defer {}
            }
            body {
                header.site-header { (nav()) }
                main {
                    div #flash {
                        @if let Some(flash) = flash {
                            div class=(flash.kind.class()) role=(flash.kind.role()) { (flash.message) }
                        }
                    }
                    (content)
                }
            }
        }
    }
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
            // A plain form: the browser sends a same-origin `Origin`, which
            // passes the CSRF check.
            form.logout method="post" action="/logout" {
                button type="submit" { "Log out" }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use maud::html;

    use super::{Flash, FlashKind, page};
    use crate::assets::{self, HTMX, HTMX_SSE, STYLESHEET};

    /// The page as reviewable text: one tag per line, and the asset versions
    /// masked so a stylesheet edit does not churn the snapshot.
    fn render(title: &str, flash: Option<&Flash>) -> String {
        let html = page(title, flash, &html! { p { "Body & <text>" } }).into_string();
        html.replace(&assets::url(STYLESHEET), "/assets/app.css?v=[version]")
            .replace(&assets::url(HTMX), "/assets/htmx.min.js?v=[version]")
            .replace(&assets::url(HTMX_SSE), "/assets/htmx-ext-sse.min.js?v=[version]")
            .replace("><", ">\n<")
    }

    #[test]
    fn layout_without_flash() {
        insta::assert_snapshot!(render("Monitors", None));
    }

    #[test]
    fn layout_with_error_flash() {
        let flash = Flash::new(FlashKind::Error, "Could not save <monitor>");
        insta::assert_snapshot!(render("Monitors", Some(&flash)));
    }

    #[test]
    fn flash_kinds_have_distinct_classes() {
        let kinds = [FlashKind::Info, FlashKind::Success, FlashKind::Error];
        for kind in kinds {
            let html = render("t", Some(&Flash::new(kind, "m")));
            assert!(html.contains(kind.class()), "{html}");
        }
        assert_eq!(FlashKind::Info.role(), "status");
        assert_eq!(FlashKind::Error.role(), "alert");
    }
}
