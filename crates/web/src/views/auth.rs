//! The login page and the one-time setup page.

use maud::{Markup, html};

use super::{Flash, page};

/// The login form, keeping the `username` already typed.
#[must_use]
pub fn login(flash: Option<&Flash>, username: &str) -> Markup {
    let content = html! {
        section.auth {
            h1 { "Log in" }
            form method="post" action="/login" {
                label for="username" { "Username" }
                input #username type="text" name="username" value=(username)
                    autocomplete="username" required autofocus;
                label for="password" { "Password" }
                input #password type="password" name="password"
                    autocomplete="current-password" required;
                button type="submit" { "Log in" }
            }
        }
    };
    page("Log in", flash, &content)
}

/// The setup form that creates the admin account, keeping the `username`
/// already typed.
#[must_use]
pub fn setup(flash: Option<&Flash>, username: &str, min_password_chars: usize) -> Markup {
    let content = html! {
        section.auth {
            h1 { "Set up valycheck" }
            p { "Create the admin account. This page goes away once it exists." }
            form method="post" action="/setup" {
                label for="username" { "Username" }
                input #username type="text" name="username" value=(username)
                    autocomplete="username" required autofocus;
                label for="password" { "Password" }
                input #password type="password" name="password" minlength=(min_password_chars)
                    autocomplete="new-password" required;
                label for="confirm" { "Confirm password" }
                input #confirm type="password" name="confirm" minlength=(min_password_chars)
                    autocomplete="new-password" required;
                button type="submit" { "Create admin" }
            }
        }
    };
    page("Set up", flash, &content)
}
