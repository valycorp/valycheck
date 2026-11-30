//! The account page: the admin's TOTP second factor, set up and turned off.

use std::fmt::Write as _;

use maud::{Markup, PreEscaped, html};
use qrcode::{Color, QrCode};

use super::{Flash, page};

/// Where the second factor stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TotpView<'a> {
    /// Off: offer to set it up.
    Off,
    /// A new key waits for a code from the app.
    Enrolling {
        /// The `otpauth://` URI, shown as a QR code and as text.
        uri: &'a str,
        /// The key in base32, for typing in by hand.
        secret: &'a str,
    },
    /// On, with this many recovery codes left.
    On {
        /// Unused recovery codes.
        recovery_left: u64,
    },
}

/// The account page for `username`.
#[must_use]
pub fn page_for(flash: Option<&Flash>, username: &str, totp: &TotpView<'_>) -> Markup {
    let content = html! {
        section.account {
            h1 { "Account" }
            p { "Logged in as " strong { (username) } "." }
            h2 { "Two-factor authentication" }
            @match totp {
                TotpView::Off => {
                    p { "Off. With it on, logging in also takes a six-digit code from an \
                         authenticator app." }
                    form method="post" action="/account/totp/enrol" {
                        button type="submit" { "Set up two-factor authentication" }
                    }
                }
                TotpView::Enrolling { uri, secret } => {
                    p { "Scan this code with an authenticator app, or enter the key by hand." }
                    @if let Some(qr) = qr_svg(uri) {
                        div.qr { (qr) }
                    }
                    p { "Key: " code.totp-secret { (secret) } }
                    details {
                        summary { "Setup URI" }
                        code.totp-uri { (uri) }
                    }
                    form method="post" action="/account/totp/confirm" {
                        label for="code" { "Code from the app" }
                        input #code type="text" name="code" inputmode="numeric"
                            autocomplete="one-time-code" pattern="[0-9 ]{6,7}" required autofocus;
                        button type="submit" { "Turn on" }
                    }
                }
                TotpView::On { recovery_left } => {
                    p { "On. " (recovery_left) " recovery codes left." }
                    form method="post" action="/account/totp/disable" {
                        label for="code" { "Code or recovery code" }
                        input #code type="text" name="code" autocomplete="one-time-code" required;
                        button type="submit" { "Turn off" }
                    }
                    p { "New recovery codes replace every unused one." }
                    form method="post" action="/account/totp/recovery" {
                        label for="recovery-code" { "Code or recovery code" }
                        input #recovery-code type="text" name="code" autocomplete="one-time-code"
                            required;
                        button type="submit" { "Regenerate recovery codes" }
                    }
                }
            }
        }
    };
    page("Account", flash, &content)
}

/// The recovery codes, shown once after the second factor is turned on.
#[must_use]
pub fn recovery_codes(codes: &[String]) -> Markup {
    let content = html! {
        section.account {
            h1 { "Two-factor authentication is on" }
            p { "Keep these recovery codes somewhere safe. Each logs in once in place of a \
                 code, should the app be lost. They are not shown again." }
            ul.recovery-codes {
                @for code in codes {
                    li { code.recovery { (code) } }
                }
            }
            p { a href="/account" { "Back to the account" } }
        }
    };
    page("Recovery codes", None, &content)
}

/// `text` as a QR code in SVG, one path of dark modules inside a quiet
/// zone of four; `None` when it does not fit in a QR code.
fn qr_svg(text: &str) -> Option<Markup> {
    let code = QrCode::new(text.as_bytes()).ok()?;
    let width = code.width();
    let mut path = String::new();
    for (y, row) in code.to_colors().chunks(width).enumerate() {
        for (x, color) in row.iter().enumerate() {
            if *color == Color::Dark {
                let _ = write!(path, "M{x},{y}h1v1h-1z");
            }
        }
    }
    let size = width.saturating_add(8);
    Some(html! {
        svg xmlns="http://www.w3.org/2000/svg" viewBox=(format!("-4 -4 {size} {size}"))
            width="200" height="200" shape-rendering="crispEdges" role="img"
            aria-label="QR code of the setup URI" {
            rect x="-4" y="-4" width=(size) height=(size) fill="#fff" {}
            path d=(PreEscaped(path)) fill="#000" {}
        }
    })
}

#[cfg(test)]
mod tests {
    use super::{TotpView, page_for, qr_svg, recovery_codes};

    #[test]
    fn the_qr_code_is_an_svg_path() {
        let svg = qr_svg("otpauth://totp/valycheck:admin?secret=ABC").unwrap().into_string();
        assert!(svg.starts_with("<svg"), "{svg}");
        assert!(svg.contains("<path d=\"M"), "{svg}");
    }

    #[test]
    fn each_state_renders() {
        let off = page_for(None, "admin", &TotpView::Off).into_string();
        assert!(off.contains("/account/totp/enrol"), "{off}");
        let uri = "otpauth://totp/valycheck:admin?secret=ABC&issuer=valycheck";
        let enrolling =
            page_for(None, "admin", &TotpView::Enrolling { uri, secret: "ABC" }).into_string();
        assert!(enrolling.contains("<svg") && enrolling.contains("secret=ABC&amp;issuer"));
        let on = page_for(None, "admin", &TotpView::On { recovery_left: 3 }).into_string();
        assert!(on.contains("3 recovery codes left") && on.contains("/account/totp/disable"));
        assert!(on.contains("/account/totp/recovery"), "{on}");
        let codes = recovery_codes(&["abcd-efgh".to_owned()]).into_string();
        assert!(codes.contains("<code class=\"recovery\">abcd-efgh</code>"), "{codes}");
    }
}
