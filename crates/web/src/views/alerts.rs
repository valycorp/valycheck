//! The alerting pages: alerts (firing, resolved, history) and receivers
//! (configuration, send history, "send test").
//!
//! The alerts page subscribes to [`EVENTS_URL`]: each of its three sections
//! is replaced by the SSE event of the same name ([`sections`]). A receiver
//! card replaces itself with the card the test send answers.

use jiff::Timestamp;
use maud::{Markup, html};
use valycheck_notify::TEST_GROUP_KEY;
use valycheck_store::{SendRecord, StoredAlert};

use super::layout::{self, FlashKind, alert};
use super::monitor_form::monitor_path;
use crate::alerts::{EVENTS_URL, ReceiverInfo};

/// The SSE event, and section, of the firing alerts.
pub(crate) const FIRING_EVENT: &str = "firing";
/// The SSE event, and section, of the recently resolved alerts.
pub(crate) const RESOLVED_EVENT: &str = "resolved";
/// The SSE event, and section, of the alert history.
pub(crate) const HISTORY_EVENT: &str = "history";

/// Labels every alert carries, shown elsewhere in a row.
const SHOWN_APART: [&str; 2] = ["alertname", "monitor"];

/// What the alerts page shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Alerts {
    /// Every firing alert, oldest first.
    pub firing: Vec<StoredAlert>,
    /// The latest resolved alerts, the latest resolved first.
    pub resolved: Vec<StoredAlert>,
    /// The latest episodes, the latest started first.
    pub history: Vec<StoredAlert>,
}

/// The alerts page.
#[must_use]
pub(crate) fn page(alerts: &Alerts, now: Timestamp) -> Markup {
    let content = html! {
        section.alerts hx-ext="sse" sse-connect=(EVENTS_URL) {
            header.alerts-header {
                h1 { "Alerts" }
                a.btn href="/receivers" data-variant="outline" { "Receivers" }
            }
            @for (name, markup) in sections(alerts, now) {
                section id={ "alerts-" (name) } sse-swap=(name) { (markup) }
            }
        }
    };
    layout::page("Alerts", None, &content)
}

/// Each section's SSE event name and content, in page order.
#[must_use]
pub(crate) fn sections(alerts: &Alerts, now: Timestamp) -> [(&'static str, Markup); 3] {
    [
        (FIRING_EVENT, section("Firing", "No alerts are firing.", &alerts.firing, now)),
        (RESOLVED_EVENT, section("Resolved", "No alerts resolved yet.", &alerts.resolved, now)),
        (HISTORY_EVENT, section("History", "No alerts yet.", &alerts.history, now)),
    ]
}

fn section(title: &str, empty: &str, alerts: &[StoredAlert], now: Timestamp) -> Markup {
    html! {
        h2 { (title) " (" (alerts.len()) ")" }
        @if alerts.is_empty() {
            p.hint { (empty) }
        } @else {
            table.table {
                thead {
                    tr {
                        th scope="col" { "State" }
                        th scope="col" { "Monitor" }
                        th scope="col" { "Labels" }
                        th scope="col" { "Summary" }
                        th scope="col" { "Started" }
                        th scope="col" { "Resolved" }
                        th scope="col" class="num" { "Duration" }
                    }
                }
                tbody {
                    @for alert in alerts { (row(alert, now)) }
                }
            }
        }
    }
}

fn row(alert: &StoredAlert, now: Timestamp) -> Markup {
    let name = alert.labels.get("monitor").map_or(alert.monitor.as_str(), String::as_str);
    let (class, state) = if alert.ended_at.is_some() {
        ("badge badge-up", "Resolved")
    } else {
        ("badge badge-down", "Firing")
    };
    html! {
        tr {
            td { span class=(class) { (state) } }
            td.name { a href=(monitor_path(&alert.monitor)) { (name) } }
            td {
                @for (key, value) in alert.labels.iter().filter(|(k, _)| !SHOWN_APART.contains(&k.as_str())) {
                    span.badge data-variant="outline" { (key) "=" (value) }
                    " "
                }
            }
            td.wrap { (alert.annotations.get("summary").map_or("", String::as_str)) }
            td.time { (format_time(alert.started_at)) }
            td.time { (alert.ended_at.map_or_else(|| "–".to_owned(), format_time)) }
            td.num { (format_span(alert.started_at, alert.ended_at.unwrap_or(now))) }
        }
    }
}

/// How a test send went, shown on top of the receiver's card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TestResult {
    /// The receiver took it.
    Sent,
    /// It failed, for this reason.
    Failed(String),
    /// This valycheck cannot send tests (nothing implements them).
    Unavailable,
}

/// One receiver's card.
#[derive(Debug)]
pub(crate) struct ReceiverCard<'a> {
    pub receiver: &'a ReceiverInfo,
    /// Its latest sends, the latest first.
    pub sends: &'a [SendRecord],
    /// The test send it answers, if it does.
    pub result: Option<TestResult>,
}

/// The receivers page, over each receiver's rendered card.
#[must_use]
pub(crate) fn receivers_page(cards: &[Markup]) -> Markup {
    let content = html! {
        section.receivers {
            h1 { "Receivers" }
            p.hint { "Receivers are configured in " code { "valycheck.toml" } "." }
            @if cards.is_empty() {
                p.hint { "No receivers configured: alerts show on the " a href="/alerts" { "alerts page" } " only." }
            }
            @for card in cards { (card) }
        }
    };
    layout::page("Receivers", None, &content)
}

/// A receiver's card: what it is, a test button and its send history.
#[must_use]
pub(crate) fn receiver_card(card: &ReceiverCard<'_>) -> Markup {
    let receiver = card.receiver;
    html! {
        section.card.receiver {
            header {
                h2 { (receiver.name) }
                p {
                    span.badge data-variant="outline" { (receiver.kind) }
                    " "
                    span.target { (receiver.target) }
                }
                form.card-action hx-post="/receivers/test" hx-target="closest .receiver"
                    hx-swap="outerHTML" {
                    input type="hidden" name="receiver" value=(receiver.name);
                    button.btn type="submit" data-variant="outline" { "Send test" }
                }
            }
            section {
                @if let Some(result) = &card.result { (test_result(result)) }
                h3 { "Send history" }
                @if card.sends.is_empty() {
                    p.hint { "Nothing sent yet." }
                } @else {
                    table.table {
                        thead {
                            tr {
                                th scope="col" { "Time" }
                                th scope="col" { "Result" }
                                th scope="col" { "Notification" }
                                th scope="col" { "Error" }
                            }
                        }
                        tbody {
                            @for send in card.sends { (send_row(send)) }
                        }
                    }
                }
            }
        }
    }
}

fn test_result(result: &TestResult) -> Markup {
    match result {
        TestResult::Sent => alert(FlashKind::Success, "Test notification sent."),
        TestResult::Failed(error) => {
            alert(FlashKind::Error, &format!("Test notification failed: {error}"))
        }
        TestResult::Unavailable => alert(FlashKind::Error, "Test notifications are not available."),
    }
}

fn send_row(send: &SendRecord) -> Markup {
    let (class, result) = if send.error.is_some() {
        ("badge badge-down", "Failed")
    } else {
        ("badge badge-up", "Sent")
    };
    html! {
        tr {
            td.time { (format_time(send.at)) }
            td { span class=(class) { (result) } }
            td {
                @if send.group_key == TEST_GROUP_KEY {
                    "Test"
                } @else {
                    (send.firing.len()) " firing, " (send.resolved.len()) " resolved"
                    " "
                    span.badge data-variant="outline" { (send.group_key) }
                }
            }
            td.wrap { (send.error.as_deref().unwrap_or("")) }
        }
    }
}

fn format_time(at: Timestamp) -> String {
    at.strftime("%Y-%m-%d %H:%M:%S UTC").to_string()
}

/// The time from `from` to `to` in its two largest units, such as
/// `2h 5m`; `0s` when `to` is not later.
fn format_span(from: Timestamp, to: Timestamp) -> String {
    let secs = to.as_second().saturating_sub(from.as_second()).max(0);
    let parts =
        [(secs / 86_400, "d"), (secs / 3600 % 24, "h"), (secs / 60 % 60, "m"), (secs % 60, "s")];
    let shown: Vec<String> = parts
        .iter()
        .skip_while(|(n, _)| *n == 0)
        .take(2)
        .filter(|(n, _)| *n > 0)
        .map(|(n, unit)| format!("{n}{unit}"))
        .collect();
    if shown.is_empty() { "0s".to_owned() } else { shown.join(" ") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_show_their_two_largest_units() {
        let at = |s: i64| Timestamp::from_second(s.checked_add(1_800_000_000).unwrap()).unwrap();
        assert_eq!(format_span(at(0), at(0)), "0s");
        assert_eq!(format_span(at(10), at(0)), "0s");
        assert_eq!(format_span(at(0), at(45)), "45s");
        assert_eq!(format_span(at(0), at(2 * 3600 + 5 * 60 + 7)), "2h 5m");
        assert_eq!(format_span(at(0), at(86_400 + 30)), "1d");
        assert_eq!(format_span(at(0), at(3 * 86_400 + 4 * 3600)), "3d 4h");
    }
}
