//! The monitor list: monitors grouped by their labels, one row each with a
//! status pill, the last latency, the last 24 hours' uptime and uptime bars.
//!
//! Every row has an `id` and an `sse-swap` event name from [`dom_id`], so the
//! live stream (`/monitors/events`) can replace a single row with a fresh
//! [`row`].

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::time::Duration;

use maud::{Markup, html};
use valycheck_core::{Health, Labels, MonitorId};

use super::charts::{Bucket, uptime_bars};
use super::monitor_form::monitor_path;
use super::page;

/// Where the list's rows stream from.
pub const EVENTS_URL: &str = "/monitors/events";

/// One monitor as the list shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The monitor.
    pub id: MonitorId,
    /// Its name.
    pub name: String,
    /// Its labels, which pick its group.
    pub labels: Labels,
    /// Its current health; `None` before its first check.
    pub health: Option<Health>,
    /// The latency of its last check, when that check measured one.
    pub latency: Option<Duration>,
    /// Its uptime over the last 24 hours, as a percentage; `None` with no
    /// counted checks.
    pub uptime: Option<f64>,
    /// One bucket per hour of the last 24, oldest first, for the uptime bars.
    pub hours: Vec<Bucket>,
}

/// The HTML `id` of a monitor's row, also the name of its SSE event.
///
/// It is `monitor-` and the id's bytes in hex, since a monitor id is free text
/// and neither an `id` nor an SSE event name may hold just any.
#[must_use]
pub fn dom_id(id: &MonitorId) -> String {
    let mut out = String::from("monitor-");
    for byte in id.as_str().bytes() {
        // Writing to a String cannot fail.
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// The monitor list page.
///
/// Monitors with the same labels form a group; groups are ordered by their
/// labels, the unlabelled group last, and rows by name within a group.
#[must_use]
pub fn list(rows: &[Row]) -> Markup {
    let content = html! {
        section.monitors hx-ext="sse" sse-connect=(EVENTS_URL) {
            h1 { "Monitors" }
            @if rows.is_empty() {
                p.empty { "No monitors yet." }
            }
            @for (labels, rows) in groups(rows) {
                section.monitor-group {
                    h2 { (group_heading(labels)) }
                    table.monitor-table {
                        thead {
                            tr {
                                th scope="col" { "Monitor" }
                                th scope="col" { "Status" }
                                th scope="col" { "Latency" }
                                th scope="col" { "Uptime 24h" }
                                th scope="col" { "Last 24 hours" }
                            }
                        }
                        tbody {
                            @for row in rows { (self::row(row)) }
                        }
                    }
                }
            }
        }
    };
    page("Monitors", None, &content)
}

/// One monitor's table row; it swaps itself out for the next one the stream
/// sends.
#[must_use]
pub fn row(row: &Row) -> Markup {
    let id = dom_id(&row.id);
    let (class, status) = pill(row.health);
    html! {
        tr id=(id) sse-swap=(id) hx-swap="outerHTML" {
            td.name { a href=(monitor_path(&row.id)) { (row.name) } }
            td { span class=(class) { (status) } }
            td.num { (row.latency.map_or_else(|| "–".to_owned(), format_latency)) }
            td.num { (row.uptime.map_or_else(|| "–".to_owned(), format_percent)) }
            td { (uptime_bars(&row.hours)) }
        }
    }
}

/// The rows by group: labelled groups in label order, then the unlabelled.
fn groups(rows: &[Row]) -> Vec<(&Labels, Vec<&Row>)> {
    let mut groups: BTreeMap<(bool, &Labels), Vec<&Row>> = BTreeMap::new();
    for row in rows {
        groups.entry((row.labels.is_empty(), &row.labels)).or_default().push(row);
    }
    groups
        .into_iter()
        .map(|((_, labels), mut rows)| {
            rows.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
            (labels, rows)
        })
        .collect()
}

fn group_heading(labels: &Labels) -> Markup {
    html! {
        @if labels.is_empty() {
            "No labels"
        } @else {
            @for (key, value) in labels {
                span.label { (key) "=" (value) }
                " "
            }
        }
    }
}

/// The pill's class and text for a health.
pub(crate) fn pill(health: Option<Health>) -> (&'static str, String) {
    match health {
        None => ("pill pill-none", "No data".to_owned()),
        Some(Health::Up) => ("pill pill-up", "Up".to_owned()),
        Some(Health::Down) => ("pill pill-down", "Down".to_owned()),
        Some(Health::Pending { attempt }) => ("pill pill-pending", format!("Pending ({attempt})")),
        Some(Health::Maintenance) => ("pill pill-maintenance", "Maintenance".to_owned()),
        Some(Health::Paused) => ("pill pill-paused", "Paused".to_owned()),
    }
}

pub(crate) fn format_latency(latency: Duration) -> String {
    match latency.as_millis() {
        0 => "<1 ms".to_owned(),
        ms => format!("{ms} ms"),
    }
}

/// Two decimals, rounded down, so 99.999% never reads as 100%.
pub(crate) fn format_percent(percent: f64) -> String {
    let floored = (percent * 100.0).floor() / 100.0;
    if floored >= 100.0 { "100%".to_owned() } else { format!("{floored:.2}%") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, labels: &[(&str, &str)]) -> Row {
        Row {
            id: MonitorId::new(id),
            name: id.to_owned(),
            labels: labels.iter().map(|&(k, v)| (k.to_owned(), v.to_owned())).collect(),
            health: None,
            latency: None,
            uptime: None,
            hours: Vec::new(),
        }
    }

    #[test]
    fn dom_ids_are_hex_of_the_id() {
        assert_eq!(dom_id(&MonitorId::new("a b")), "monitor-612062");
        assert_eq!(dom_id(&MonitorId::new("é")), "monitor-c3a9");
    }

    #[test]
    fn groups_by_labels_unlabelled_last_rows_by_name() {
        let rows = [
            row("z", &[]),
            row("web", &[("team", "core")]),
            row("api", &[("team", "core")]),
            row("db", &[("env", "prod")]),
        ];
        let groups: Vec<(Vec<&str>, Vec<&str>)> = groups(&rows)
            .into_iter()
            .map(|(labels, rows)| {
                (
                    labels.values().map(String::as_str).collect(),
                    rows.iter().map(|r| r.name.as_str()).collect(),
                )
            })
            .collect();
        assert_eq!(
            groups,
            [(vec!["prod"], vec!["db"]), (vec!["core"], vec!["api", "web"]), (vec![], vec!["z"])]
        );
    }

    #[test]
    fn pills_name_every_health() {
        assert_eq!(pill(None).1, "No data");
        assert_eq!(
            pill(Some(Health::Pending { attempt: 2 })),
            ("pill pill-pending", "Pending (2)".to_owned())
        );
        assert_eq!(pill(Some(Health::Down)).0, "pill pill-down");
    }

    #[test]
    fn numbers_are_formatted_for_people() {
        assert_eq!(format_latency(Duration::from_micros(400)), "<1 ms");
        assert_eq!(format_latency(Duration::from_millis(42)), "42 ms");
        assert_eq!(format_percent(100.0), "100%");
        assert_eq!(format_percent(99.999), "99.99%");
        assert_eq!(format_percent(50.0), "50.00%");
    }

    #[test]
    fn empty_list_says_so() {
        let html = list(&[]).into_string();
        assert!(html.contains("No monitors yet."), "{html}");
        assert!(html.contains(r#"sse-connect="/monitors/events""#), "{html}");
    }
}
