//! The public status page: a heading, the overall state, and one row per
//! selected monitor with its health, 24-hour uptime and hourly uptime bars.
//!
//! It has its own layout, without the dashboard's navigation, and loads no
//! JavaScript: it refreshes itself every minute with `<meta http-equiv>`.

use axum::http::StatusCode;
use maud::{DOCTYPE, Markup, html};
use valycheck_core::Health;

use super::charts::{Bucket, uptime_bars};
use super::monitors::{Row, format_percent};
use crate::assets;
use crate::status::StatusPage;

/// How often the page reloads itself, in seconds.
const REFRESH_S: u32 = 60;

/// One monitor as a status page shows it: nothing that says how or where
/// it is checked.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The monitor's name.
    pub name: String,
    /// Its current health; `None` before its first check.
    pub health: Option<Health>,
    /// Its uptime over the last 24 hours, as a percentage.
    pub uptime: Option<f64>,
    /// One bucket per hour of the last 24, oldest first.
    pub hours: Vec<Bucket>,
}

impl From<Row> for Entry {
    fn from(row: Row) -> Self {
        Self { name: row.name, health: row.health, uptime: row.uptime, hours: row.hours }
    }
}

/// What the page says about its monitors as a whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overall {
    /// Every checked monitor is up.
    Operational,
    /// Some monitor is failing checks but not yet down.
    Degraded,
    /// Some, not all, of the checked monitors are down.
    PartialOutage,
    /// Every checked monitor is down.
    MajorOutage,
    /// Nothing is down or failing, and some monitor is in maintenance.
    Maintenance,
    /// No monitor has been checked (or every one is paused).
    NoData,
}

impl Overall {
    /// The state of `entries` together. Paused and never-checked monitors
    /// do not count.
    #[must_use]
    pub fn of(entries: &[Entry]) -> Self {
        Self::of_healths(entries.iter().map(|entry| entry.health))
    }

    /// The state of monitors with these healths together (`None`: never
    /// checked). Paused and never-checked monitors do not count.
    #[must_use]
    pub fn of_healths(healths: impl IntoIterator<Item = Option<Health>>) -> Self {
        let healths: Vec<Health> =
            healths.into_iter().flatten().filter(|health| *health != Health::Paused).collect();
        let down = healths.iter().filter(|h| **h == Health::Down).count();
        if down > 0 {
            return if down == healths.len() { Self::MajorOutage } else { Self::PartialOutage };
        }
        if healths.iter().any(|h| matches!(h, Health::Pending { .. })) {
            Self::Degraded
        } else if healths.contains(&Health::Maintenance) {
            Self::Maintenance
        } else if healths.is_empty() {
            Self::NoData
        } else {
            Self::Operational
        }
    }

    const fn class(self) -> &'static str {
        match self {
            Self::Operational => "overall overall-up",
            Self::Degraded => "overall overall-pending",
            Self::PartialOutage | Self::MajorOutage => "overall overall-down",
            Self::Maintenance => "overall overall-maintenance",
            Self::NoData => "overall overall-none",
        }
    }

    const fn text(self) -> &'static str {
        match self {
            Self::Operational => "All systems operational",
            Self::Degraded => "Degraded performance",
            Self::PartialOutage => "Partial outage",
            Self::MajorOutage => "Major outage",
            Self::Maintenance => "Under maintenance",
            Self::NoData => "No data yet",
        }
    }
}

/// The status page `page` over `entries`, in the order given.
#[must_use]
pub fn page(page: &StatusPage, entries: &[Entry]) -> Markup {
    let overall = Overall::of(entries);
    let content = html! {
        section.status-page {
            h1 { (page.title) }
            @if let Some(description) = &page.description {
                p.description { (description) }
            }
            p class=(overall.class()) role="status" { (overall.text()) }
            @if entries.is_empty() {
                p.empty { "No monitors on this page." }
            } @else {
                table.monitor-table {
                    thead {
                        tr {
                            th scope="col" { "Service" }
                            th scope="col" { "Status" }
                            th scope="col" { "Uptime 24h" }
                            th scope="col" { "Last 24 hours" }
                        }
                    }
                    tbody {
                        @for entry in entries {
                            @let (class, text) = pill(entry.health);
                            tr {
                                td.name { (entry.name) }
                                td { span class=(class) { (text) } }
                                td.num { (entry.uptime.map_or_else(|| "–".to_owned(), format_percent)) }
                                td { (uptime_bars(&entry.hours)) }
                            }
                        }
                    }
                }
            }
        }
    };
    layout(&page.title, Some(REFRESH_S), &content)
}

/// A public `404`: no status page has that slug.
#[must_use]
pub fn not_found() -> (StatusCode, Markup) {
    error(StatusCode::NOT_FOUND, "There is no status page at this address.")
}

/// A public `500`: the page could not be read from the store.
#[must_use]
pub fn unavailable() -> (StatusCode, Markup) {
    error(StatusCode::INTERNAL_SERVER_ERROR, "This status page is unavailable right now.")
}

fn error(status: StatusCode, message: &str) -> (StatusCode, Markup) {
    let reason = status.canonical_reason().unwrap_or("Error");
    let content = html! {
        section.error-page {
            p.status { (status.as_str()) }
            h1 { (reason) }
            p { (message) }
        }
    };
    (status, layout(reason, None, &content))
}

/// The public layout: the stylesheet only, no navigation, no scripts.
fn layout(title: &str, refresh: Option<u32>, content: &Markup) -> Markup {
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                @if let Some(seconds) = refresh {
                    meta http-equiv="refresh" content=(seconds);
                }
                title { (title) }
                link rel="stylesheet" href=(assets::url(assets::STYLESHEET));
            }
            body {
                main { (content) }
                footer.status-footer { "Powered by valycheck" }
            }
        }
    }
}

/// The public pill for a health: a pending monitor reads as degraded, and
/// its retry count stays private.
const fn pill(health: Option<Health>) -> (&'static str, &'static str) {
    match health {
        None => ("pill pill-none", "No data"),
        Some(Health::Up) => ("pill pill-up", "Up"),
        Some(Health::Down) => ("pill pill-down", "Down"),
        Some(Health::Pending { .. }) => ("pill pill-pending", "Degraded"),
        Some(Health::Maintenance) => ("pill pill-maintenance", "Maintenance"),
        Some(Health::Paused) => ("pill pill-paused", "Paused"),
    }
}

#[cfg(test)]
mod tests {
    use jiff::{Timestamp, ToSpan};
    use valycheck_core::Rollup;

    use super::*;
    use crate::assets::{self, STYLESHEET};

    fn entry(name: &str, health: Option<Health>, up: u32, down: u32) -> Entry {
        let start: Timestamp = "2026-11-29T10:00:00Z".parse().unwrap();
        let rollup = Rollup { up, down, ..Rollup::default() };
        let hours = (0..3_i64)
            .map(|i| Bucket { start: start.checked_add(i.hours()).unwrap(), rollup })
            .collect();
        let uptime = rollup.uptime_percent();
        Entry { name: name.to_owned(), health, uptime, hours }
    }

    fn status_page() -> StatusPage {
        toml::from_str(
            r#"
            slug = "prod"
            title = "Example & Co status"
            description = "Production services <b>only</b>."
            matchers = ["env = prod"]
            "#,
        )
        .unwrap()
    }

    #[test]
    fn status_page_snapshot() {
        let entries = [
            entry("API", Some(Health::Up), 60, 0),
            entry("Checkout", Some(Health::Down), 30, 30),
            entry("Search", Some(Health::Pending { attempt: 2 }), 59, 1),
            entry("New thing", None, 0, 0),
        ];
        let html = page(&status_page(), &entries)
            .into_string()
            .replace(&assets::url(STYLESHEET), "/assets/app.css?v=[version]")
            .replace("><", ">\n<");
        insta::assert_snapshot!(html);
    }

    #[test]
    fn overall_state_ranks_down_over_pending_over_maintenance() {
        let of = |healths: &[Option<Health>]| {
            let entries: Vec<Entry> = healths.iter().map(|&h| entry("m", h, 0, 0)).collect();
            Overall::of(&entries)
        };
        let pending = Some(Health::Pending { attempt: 1 });
        assert_eq!(of(&[]), Overall::NoData);
        assert_eq!(of(&[None, Some(Health::Paused)]), Overall::NoData);
        assert_eq!(of(&[Some(Health::Up), None]), Overall::Operational);
        assert_eq!(of(&[Some(Health::Up), Some(Health::Maintenance)]), Overall::Maintenance);
        assert_eq!(of(&[Some(Health::Maintenance), pending]), Overall::Degraded);
        assert_eq!(of(&[Some(Health::Up), Some(Health::Down), pending]), Overall::PartialOutage);
        assert_eq!(of(&[Some(Health::Down), Some(Health::Paused)]), Overall::MajorOutage);
    }

    #[test]
    fn empty_page_and_errors_render() {
        let html = page(&status_page(), &[]).into_string();
        assert!(html.contains("No monitors on this page."), "{html}");
        assert!(html.contains("No data yet"), "{html}");
        let (status, html) = not_found();
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(!html.into_string().contains("<meta http-equiv"));
    }
}
