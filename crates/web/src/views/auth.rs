//! The login page, its second-factor step and the one-time setup page, all on the
//! signed-out frame.

use maud::{Markup, html};

use super::layout::alert;
use super::{Flash, signed_out};

/// The login form, keeping the `username` already typed, with a Google button leading to `google`.
#[must_use]
pub fn login(flash: Option<&Flash>, username: &str, google: Option<&str>) -> Markup {
    frame(
        "Sign in",
        &html! {
            form.card method="post" action="/login" {
                (notice(flash))
                header { h1 { "Sign in" } }
                div.field {
                    label for="username" { "Username" }
                    input #username type="text" name="username" value=(username)
                        autocomplete="username" required autofocus;
                }
                div.field {
                    label for="password" { "Password" }
                    input #password type="password" name="password"
                        autocomplete="current-password" required;
                }
                button.btn type="submit" { "Sign in" }
                @if let Some(url) = google {
                    a.btn href=(url) data-variant="outline" { "Sign in with Google" }
                }
            }
        },
    )
}

/// A page that moves on to `href` as it loads. After the cross-site redirect back from
/// Google, a redirect would not carry the `SameSite=Strict` session cookie; a navigation
/// this page starts does.
#[must_use]
pub fn continue_to(href: &str) -> Markup {
    frame(
        "Signing in",
        &html! {
            meta http-equiv="refresh" content={ "0;url=" (href) };
            div.card {
                header { h1 { "Signed in with Google" } }
                a.btn href=(href) { "Continue" }
            }
        },
    )
}

/// The second login step when TOTP is on: an app code or a recovery code.
#[must_use]
pub fn login_code(flash: Option<&Flash>) -> Markup {
    frame(
        "Sign in",
        &html! {
            form.card method="post" action="/login/code" {
                (notice(flash))
                header {
                    h1 { "Two-factor authentication" }
                    p { "Your password was accepted. Enter the six-digit code from your "
                        "authenticator app, or a recovery code." }
                }
                div.field {
                    label for="code" { "Code" }
                    input #code type="text" name="code" autocomplete="one-time-code"
                        required autofocus;
                }
                button.btn type="submit" { "Sign in" }
                p.hint { a href="/login" { "Start over" } }
            }
        },
    )
}

/// The setup form that creates the admin account.
#[must_use]
pub fn setup(flash: Option<&Flash>, username: &str, min_password_chars: usize) -> Markup {
    frame(
        "Set up",
        &html! {
            form.card method="post" action="/setup" {
                (notice(flash))
                header {
                    h1 { "Set up valycheck" }
                    p { "Create the admin account. This page goes away once it exists." }
                }
                div.field {
                    label for="username" { "Username" }
                    input #username type="text" name="username" value=(username)
                        autocomplete="username" required autofocus;
                }
                div.field {
                    label for="password" { "Password" }
                    input #password type="password" name="password" minlength=(min_password_chars)
                        autocomplete="new-password" required;
                }
                div.field {
                    label for="confirm" { "Confirm password" }
                    input #confirm type="password" name="confirm" minlength=(min_password_chars)
                        autocomplete="new-password" required;
                }
                button.btn type="submit" { "Create admin" }
                section {
                    h3 { "What happens next" }
                    ol.auth-steps {
                        li { "Add a monitor to watch." }
                        li { "Add a receiver, so alerts have somewhere to go." }
                    }
                }
            }
        },
    )
}

/// `body` on the signed-out page: the wordmark over it, what valycheck is under.
fn frame(title: &str, body: &Markup) -> Markup {
    signed_out(
        title,
        &html! {
            section.auth {
                p.auth-brand { "valycheck" }
                (body)
                p.auth-tagline { "Self-hosted uptime monitoring" }
            }
        },
    )
}

/// `flash` as an alert, inside the form it is about.
fn notice(flash: Option<&Flash>) -> Markup {
    flash.map_or_else(|| html! {}, |flash| alert(flash.kind, &flash.message))
}

#[cfg(test)]
mod tests {
    use super::{Flash, login, setup};
    use crate::views::{FlashKind, layout};

    #[test]
    fn login_shows_its_error_inside_the_form() {
        let flash = Flash::new(FlashKind::Error, "Wrong username or password.");
        let html = login(Some(&flash), "admin", None).into_string();
        insta::assert_snapshot!(layout::tests::reviewable(html));
    }

    #[test]
    fn setup_lists_what_happens_next() {
        let html = setup(None, "", 12).into_string();
        insta::assert_snapshot!(layout::tests::reviewable(html));
    }

    #[test]
    fn login_without_a_flash_has_no_alert() {
        assert!(!login(None, "", None).into_string().contains("alert"));
    }

    #[test]
    fn login_offers_google_only_when_it_is_on() {
        assert!(
            login(None, "", Some("https://a.test/login/google"))
                .into_string()
                .contains(r#"href="https://a.test/login/google""#)
        );
        assert!(!login(None, "", None).into_string().contains("Google"));
    }
}
