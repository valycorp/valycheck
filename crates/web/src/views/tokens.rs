//! The API tokens page: the tokens, a form to make one, and a token just
//! made, shown once.

use jiff::Timestamp;
use maud::{Markup, html};
use valycheck_store::{ApiToken, Scope};

use super::layout::{self, Flash};
use crate::tokens::{PATH, Plain, TokenForm};

/// What the page shows besides the stored tokens.
#[derive(Debug)]
pub(crate) struct Page<'a> {
    /// The create form's values.
    pub form: &'a TokenForm,
    pub flash: Option<&'a Flash>,
    /// The token just made, in the clear: this is the only time it is shown.
    pub created: Option<&'a Plain>,
}

/// The API tokens page.
#[must_use]
pub(crate) fn page(tokens: &[ApiToken], page: &Page<'_>) -> Markup {
    let content = html! {
        section.tokens {
            h1 { "API tokens" }
            p.hint {
                "A token authenticates scripts as " code { "Authorization: Bearer <token>" } ". "
                "The " code { "read" } " scope opens the JSON API under " code { "/api/v1/" } "; "
                "the " code { "metrics" } " scope opens " code { "/metrics" } " and "
                code { "/metrics/monitors" } ". Once a token with the metrics scope exists, the "
                "metrics endpoints answer only requests that carry a token."
            }
            @if let Some(plain) = page.created {
                div.new-token {
                    label for="new-token" { "Your new token" }
                    input #new-token type="text" readonly value=(plain.expose());
                }
            }
            h2 { "Tokens (" (tokens.len()) ")" }
            @if tokens.is_empty() {
                p.empty { "No tokens yet." }
            } @else {
                table.monitor-table {
                    thead { tr {
                        th scope="col" { "Name" }
                        th scope="col" { "Scopes" }
                        th scope="col" { "Created" }
                        th scope="col" { "Last used" }
                        th scope="col" { "Actions" }
                    } }
                    tbody {
                        @for token in tokens {
                            (row(token))
                        }
                    }
                }
            }
            (create_form(page.form))
        }
    };
    layout::page("API tokens", page.flash, &content)
}

fn row(token: &ApiToken) -> Markup {
    html! {
        tr {
            td.name { (token.name) }
            td {
                @for scope in &token.scopes {
                    span.label { (scope) }
                    " "
                }
            }
            td.time { (format_time(token.created_at)) }
            td.time {
                @match token.last_used_at {
                    Some(at) => (format_time(at)),
                    None => "Never",
                }
            }
            td {
                form method="post" action={ (PATH) "/" (token.id) "/revoke" } {
                    button type="submit" { "Revoke" }
                }
            }
        }
    }
}

fn create_form(form: &TokenForm) -> Markup {
    html! {
        section.monitor-form {
            h2 { "Create a token" }
            form method="post" action=(PATH) {
                fieldset {
                    label for="name" { "Name" }
                    input #name type="text" name="name" required maxlength="64" value=(form.name);
                    p.hint { "What uses it, such as prometheus or ci." }
                }
                fieldset {
                    legend { "Scopes" }
                    @for scope in Scope::ALL {
                        label.checkbox {
                            input type="checkbox" name="scope" value=(scope) checked[form.scopes.contains(&scope)];
                            " " (scope) " "
                            span.hint { (scope_hint(scope)) }
                        }
                    }
                }
                button type="submit" { "Create token" }
            }
        }
    }
}

const fn scope_hint(scope: Scope) -> &'static str {
    match scope {
        Scope::Read => "(the JSON API: monitors and alerts)",
        Scope::Metrics => "(the Prometheus endpoints)",
    }
}

fn format_time(at: Timestamp) -> String {
    at.strftime("%Y-%m-%d %H:%M UTC").to_string()
}
