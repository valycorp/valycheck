//! The maintenance page: the windows in force and a form to add a one-off
//! window.

use jiff::Timestamp;
use maud::{Markup, html};
use valycheck_notify::{Matcher, Schedule, Window, Windows};
use valycheck_store::StoredWindow;

use super::layout::{self, Flash};
use crate::maintenance::{PATH, WindowForm};

/// What the page shows.
#[derive(Debug)]
pub(crate) struct Page<'a> {
    /// The windows from `valycheck.toml`.
    pub file: &'a Windows,
    /// The windows added here, with their ids.
    pub stored: &'a [(i64, StoredWindow)],
    /// The add form's values.
    pub form: &'a WindowForm,
    pub now: Timestamp,
}

/// The maintenance page.
#[must_use]
pub(crate) fn page(page: &Page<'_>, flash: Option<&Flash>) -> Markup {
    let content = html! {
        section.maintenance {
            h1 { "Maintenance" }
            p.hint {
                "A monitor a window covers is in maintenance: its checks run, but it "
                "alerts nobody, and its alerts firing then are muted."
            }
            h2 { "From valycheck.toml (" (page.file.iter().count()) ")" }
            @if page.file.is_empty() {
                p.empty { "No windows in valycheck.toml." }
            } @else {
                table.monitor-table {
                    thead { tr {
                        th scope="col" { "State" }
                        th scope="col" { "Name" }
                        th scope="col" { "Monitors" }
                        th scope="col" { "When" }
                    } }
                    tbody {
                        @for window in page.file {
                            (file_row(window, page.now))
                        }
                    }
                }
            }
            h2 { "Added here (" (page.stored.len()) ")" }
            @if page.stored.is_empty() {
                p.empty { "No windows added here." }
            } @else {
                table.monitor-table {
                    thead { tr {
                        th scope="col" { "State" }
                        th scope="col" { "Name" }
                        th scope="col" { "Monitors" }
                        th scope="col" { "Start" }
                        th scope="col" { "End" }
                        th scope="col" { "Actions" }
                    } }
                    tbody {
                        @for (id, window) in page.stored {
                            (stored_row(*id, window, page.now))
                        }
                    }
                }
            }
            (add_form(page.form))
        }
    };
    layout::page("Maintenance", flash, &content)
}

fn state(active: bool, ended: bool) -> Markup {
    let (class, text) = match (active, ended) {
        (true, _) => ("pill pill-maintenance", "Active"),
        (false, true) => ("pill pill-none", "Ended"),
        (false, false) => ("pill pill-none", "Scheduled"),
    };
    html! { span class=(class) { (text) } }
}

fn matchers(matchers: &[String]) -> Markup {
    html! {
        @if matchers.is_empty() {
            "All monitors"
        } @else {
            @for matcher in matchers {
                span.label { (matcher) }
                " "
            }
        }
    }
}

fn file_row(window: &Window, now: Timestamp) -> Markup {
    let shown = window.matchers().iter().map(Matcher::to_string).collect::<Vec<_>>();
    let ended = matches!(window.schedule(), Schedule::Once { end, .. } if *end <= now);
    html! {
        tr {
            td { (state(window.schedule().is_active(now), ended)) }
            td.name { (window.name()) }
            td { (matchers(&shown)) }
            td { (window.schedule().to_string()) }
        }
    }
}

fn stored_row(id: i64, window: &StoredWindow, now: Timestamp) -> Markup {
    let active = window.starts_at <= now && now < window.ends_at;
    html! {
        tr {
            td { (state(active, window.ends_at <= now)) }
            td.name { (window.name) }
            td { (matchers(&window.matchers)) }
            td.time { (format_time(window.starts_at)) }
            td.time { (format_time(window.ends_at)) }
            td {
                form method="post" action={ "/maintenance/" (id) "/delete" } {
                    button type="submit" { "Delete" }
                }
            }
        }
    }
}

fn add_form(form: &WindowForm) -> Markup {
    html! {
        section.monitor-form {
            h2 { "Add a one-off window" }
            form method="post" action=(PATH) {
                fieldset {
                    label for="name" { "Name" }
                    input #name type="text" name="name" required value=(form.name);
                    label for="matchers" { "Matchers" }
                    textarea #matchers name="matchers" rows="3" { (form.matchers) }
                    p.hint {
                        "One per line, such as " code { "team = db" } " or " code { "env != prod" }
                        ", over a monitor's labels and its name (" code { "monitor" } "). None covers every monitor."
                    }
                    label for="start" { "Start" }
                    input #start type="datetime-local" name="start" required value=(form.start);
                    label for="end" { "End" }
                    input #end type="datetime-local" name="end" required value=(form.end);
                    label for="timezone" { "Time zone" }
                    input #timezone type="text" name="timezone" value=(form.timezone);
                    p.hint { "An IANA name such as Europe/Lisbon; start and end are local times there. Recurring windows are set in valycheck.toml." }
                }
                button type="submit" { "Add window" }
            }
        }
    }
}

fn format_time(at: Timestamp) -> String {
    at.strftime("%Y-%m-%d %H:%M UTC").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_window_once_over_shows_ended() {
        let at = |text: &str| text.parse::<Timestamp>().unwrap();
        let window =
            Window::once("upgrade", Vec::new(), at("2026-12-01T02:00Z"), at("2026-12-01T04:00Z"))
                .unwrap();
        let shown = |now| file_row(&window, at(now)).into_string();
        assert!(shown("2026-12-01T01:00Z").contains("Scheduled"));
        assert!(shown("2026-12-01T03:00Z").contains("Active"));
        assert!(shown("2026-12-01T04:00Z").contains("Ended"));
    }
}
