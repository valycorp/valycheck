//! The monitor list: monitors grouped by their labels, one row each with a
//! status badge, the last latency, the last 24 hours' uptime and uptime bars.
//!
//! A [`ListView`] narrows the list to the monitors whose labels match its
//! filters and picks the grouping: one group per label set, or one per value
//! of a chosen label. Each group heading rolls its monitors' health up into
//! one badge ([`Overall`]).
//!
//! Every row has an `id` and an `sse-swap` event name from [`dom_id`], so the
//! live stream (`/monitors/events`) can replace a single row with a fresh
//! [`row`].

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::time::Duration;

use maud::{Markup, html};
use valycheck_core::{Health, Labels, MonitorId};
use valycheck_notify::{MatchOp, Matcher};

use super::charts::{Bucket, uptime_bars};
use super::monitor_form::monitor_path;
use super::status::Overall;
use super::{Flash, encode, page};

/// Where the list's rows stream from.
pub const EVENTS_URL: &str = "/monitors/events";

/// The form that adds a monitor (`GET /monitors/new`), linked from the list.
const NEW_MONITOR_URL: &str = "/monitors/new";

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

/// How the list groups its monitors.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Grouping {
    /// One group per distinct label set; the unlabelled group last.
    #[default]
    LabelSet,
    /// One group per value of this label; monitors without it last.
    Label(String),
}

/// Which monitors the list shows and how it groups them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListView {
    /// A monitor is shown when its labels satisfy all of these.
    pub filters: Vec<Matcher>,
    /// How the shown monitors are grouped.
    pub grouping: Grouping,
}

impl ListView {
    /// Whether a monitor with `labels` is shown.
    #[must_use]
    pub fn selects(&self, labels: &Labels) -> bool {
        self.filters.iter().all(|matcher| matcher.matches(labels))
    }

    /// The list's URL for this view: `/`, with `label` and `group`
    /// parameters when they differ from the default.
    #[must_use]
    pub fn url(&self) -> String {
        let mut params = Vec::new();
        for matcher in &self.filters {
            params.push(format!("label={}", encode(&filter_text(matcher))));
        }
        if let Grouping::Label(name) = &self.grouping {
            params.push(format!("group={}", encode(name)));
        }
        if params.is_empty() { "/".to_owned() } else { format!("/?{}", params.join("&")) }
    }

    /// This view with `matcher` added to its filters, unless already there.
    fn with_filter(&self, matcher: Matcher) -> Self {
        let mut view = self.clone();
        if !view.filters.contains(&matcher) {
            view.filters.push(matcher);
        }
        view
    }

    /// This view without its filter at `index`.
    fn without_filter(&self, index: usize) -> Self {
        let mut view = self.clone();
        if index < view.filters.len() {
            view.filters.remove(index);
        }
        view
    }
}

/// A filter as the list writes it, in a URL and on the page: [`Matcher`]'s
/// own text, which quotes and escapes the value so it survives a round trip
/// through the parser, surrounding spaces and quotes included.
fn filter_text(matcher: &Matcher) -> String {
    matcher.to_string()
}

/// The monitor list page: the `rows` that `view` selects, grouped as it
/// says, under a form that changes the view. `names` are the label names
/// the grouping can pick from. `flash`, when given, is shown above the
/// list, such as the stored monitors that no longer load; `unloadable` are
/// their ids, each offered for deletion, as they have no edit page to delete
/// them from.
///
/// Groups are ordered by their labels, the unlabelled group last, and rows
/// by name within a group.
#[must_use]
pub fn list(
    rows: &[Row],
    view: &ListView,
    names: &[&str],
    flash: Option<&Flash>,
    unloadable: &[MonitorId],
) -> Markup {
    let shown: Vec<&Row> = rows.iter().filter(|row| view.selects(&row.labels)).collect();
    let content = html! {
        section.monitors hx-ext="sse" sse-connect=(EVENTS_URL) {
            h1 { "Monitors" }
            a.btn href=(NEW_MONITOR_URL) { "New monitor" }
            @if !unloadable.is_empty() { (unloadable_list(unloadable)) }
            @if !rows.is_empty() { (controls(view, names)) }
            @if rows.is_empty() {
                p.hint {
                    "No monitors yet. "
                    a href=(NEW_MONITOR_URL) { "Add one" }
                    " here, or as code in valycheck.toml."
                }
            } @else if shown.is_empty() {
                p.hint { "No monitors match these filters." }
            }
            @for group in groups(&shown, &view.grouping) {
                section.monitor-group {
                    h2 { (group_heading(view, &group)) " " (rollup(&group.rows)) }
                    table.table {
                        thead {
                            tr {
                                th scope="col" { "Monitor" }
                                th scope="col" { "Status" }
                                th scope="col" class="num" { "Latency" }
                                th scope="col" class="num" { "Uptime 24h" }
                                th scope="col" { "Last 24 hours" }
                            }
                        }
                        tbody {
                            @for row in &group.rows { (self::row(row)) }
                        }
                    }
                }
            }
        }
    };
    page("Monitors", flash, &content)
}

/// The stored monitors that no longer load, by id, each with a button that
/// deletes it.
fn unloadable_list(ids: &[MonitorId]) -> Markup {
    html! {
        section.monitor-group {
            h2 { "Monitors that no longer load" }
            ul {
                @for id in ids {
                    @let path = monitor_path(id);
                    li.monitor-actions {
                        code { (id.as_str()) }
                        form method="post" action={ (path) "/delete" } hx-post={ (path) "/delete" }
                            hx-confirm={ "Delete " (id.as_str()) " and all its history?" } {
                            button.btn type="submit" data-variant="destructive" { "Delete" }
                        }
                    }
                }
            }
        }
    }
}

/// The filter and grouping form, and the active filters, each with a link
/// that drops it.
fn controls(view: &ListView, names: &[&str]) -> Markup {
    let grouped_by = match &view.grouping {
        Grouping::LabelSet => None,
        Grouping::Label(name) => Some(name.as_str()),
    };
    let unlisted = grouped_by.filter(|name| !names.contains(name));
    html! {
        form.list-view method="get" action="/" {
            @for matcher in &view.filters {
                input type="hidden" name="label" value=(filter_text(matcher));
            }
            label.filter {
                span { "Filter" }
                input.input type="text" name="label" placeholder="env=prod or team!=core";
            }
            label.filter {
                span { "Group by" }
                select.select name="group" {
                    option value="" selected[grouped_by.is_none()] { "label set" }
                    @for name in names.iter().copied().chain(unlisted) {
                        option value=(name) selected[grouped_by == Some(name)] { (name) }
                    }
                }
            }
            button.btn type="submit" data-variant="outline" { "Apply" }
            @if *view != ListView::default() {
                " " a.btn href="/" data-variant="ghost" { "Reset" }
            }
        }
        @if !view.filters.is_empty() {
            p.active-filters {
                "Only monitors with "
                @for (index, matcher) in view.filters.iter().enumerate() {
                    @let text = filter_text(matcher);
                    span.badge data-variant="outline" {
                        (text) " "
                        a href=(view.without_filter(index).url()) aria-label={ "Remove " (text) } { "×" }
                    }
                    " "
                }
            }
        }
    }
}

/// One group of the list: the labels its monitors share and its rows.
#[derive(Debug)]
struct Group<'a> {
    /// The labels that make the group, as `(name, value)`; empty for the
    /// group of monitors without any (or without the grouping label).
    labels: Vec<(&'a str, &'a str)>,
    /// For the grouping by one label, its name.
    by: Option<&'a str>,
    rows: Vec<&'a Row>,
}

/// The rows by group: labelled groups in label order, then the unlabelled.
fn groups<'a>(rows: &[&'a Row], grouping: &'a Grouping) -> Vec<Group<'a>> {
    type Key<'a> = (bool, Vec<(&'a str, &'a str)>);
    let by = match grouping {
        Grouping::LabelSet => None,
        Grouping::Label(name) => Some(name.as_str()),
    };
    let mut groups: BTreeMap<Key<'a>, Vec<&'a Row>> = BTreeMap::new();
    for &row in rows {
        let labels: Vec<(&str, &str)> = match by {
            None => row.labels.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect(),
            Some(name) => row
                .labels
                .get_key_value(name)
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .into_iter()
                .collect(),
        };
        groups.entry((labels.is_empty(), labels)).or_default().push(row);
    }
    groups
        .into_iter()
        .map(|((_, labels), mut rows)| {
            rows.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
            Group { labels, by, rows }
        })
        .collect()
}

/// A group's labels, each a link that adds it to the filters.
fn group_heading(view: &ListView, group: &Group<'_>) -> Markup {
    html! {
        @if group.labels.is_empty() {
            @match group.by {
                None => "No labels",
                Some(name) => { "No " span.badge data-variant="outline" { (name) } " label" },
            }
        } @else {
            @for &(name, value) in &group.labels {
                @if let Ok(matcher) = Matcher::new(name, MatchOp::Equal, value) {
                    a.badge data-variant="outline" href=(view.with_filter(matcher).url())
                        title="Show only this label" {
                        (name) "=" (value)
                    }
                } @else {
                    span.badge data-variant="outline" { (name) "=" (value) }
                }
                " "
            }
        }
    }
}

/// A group's health in one badge, and how many of its monitors are up.
fn rollup(rows: &[&Row]) -> Markup {
    let (class, text) = match Overall::of_healths(rows.iter().map(|row| row.health)) {
        Overall::Operational => ("badge badge-up", "All up"),
        Overall::Degraded => ("badge badge-pending", "Degraded"),
        Overall::PartialOutage => ("badge badge-down", "Partial outage"),
        Overall::MajorOutage => ("badge badge-down", "All down"),
        Overall::Maintenance => ("badge badge-maintenance", "Maintenance"),
        Overall::NoData => ("badge badge-none", "No data"),
    };
    let up = rows.iter().filter(|row| row.health == Some(Health::Up)).count();
    html! {
        span.rollup {
            span class=(class) { (text) }
            " "
            span.count { (up) "/" (rows.len()) " up" }
        }
    }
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

/// The status badge's class and text for a health: a solid Basecoat badge in
/// the colour of the health.
pub(crate) fn pill(health: Option<Health>) -> (&'static str, String) {
    match health {
        None => ("badge badge-none", "No data".to_owned()),
        Some(Health::Up) => ("badge badge-up", "Up".to_owned()),
        Some(Health::Down) => ("badge badge-down", "Down".to_owned()),
        Some(Health::Pending { attempt }) => {
            ("badge badge-pending", format!("Pending ({attempt})"))
        }
        Some(Health::Maintenance) => ("badge badge-maintenance", "Maintenance".to_owned()),
        Some(Health::Paused) => ("badge badge-paused", "Paused".to_owned()),
    }
}

pub(crate) fn format_latency(latency: Duration) -> String {
    match latency.as_millis() {
        0 => "<1 ms".to_owned(),
        ms => format!("{ms} ms"),
    }
}

/// Two decimals, rounded down, so 99.999% never reads as 100%; a whole
/// 100 % or 0 % has no decimals.
pub(crate) fn format_percent(percent: f64) -> String {
    if percent >= 100.0 {
        return "100%".to_owned();
    }
    if percent <= 0.0 {
        return "0%".to_owned();
    }
    // The nudge undoes the rounding of the product: 4.35 comes out as
    // 434.999…, and flooring that prints a hundredth too little. It is far
    // below the smallest gap two uptages can have (100 % spread over
    // u32::MAX checks is 2.3e-6 hundredths), so nothing below 100 % is
    // nudged up to it.
    let floored = percent.mul_add(100.0, 1e-9).floor() / 100.0;
    format!("{floored:.2}%")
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
        let groups = names(&rows, &Grouping::LabelSet);
        assert_eq!(
            groups,
            [(vec!["prod"], vec!["db"]), (vec!["core"], vec!["api", "web"]), (vec![], vec!["z"])]
        );
    }

    /// A group's label values and row names.
    type Names<'a> = (Vec<&'a str>, Vec<&'a str>);

    /// Each group's label values and row names.
    fn names<'a>(rows: &'a [Row], grouping: &'a Grouping) -> Vec<Names<'a>> {
        let rows: Vec<&Row> = rows.iter().collect();
        groups(&rows, grouping)
            .into_iter()
            .map(|group| {
                (
                    group.labels.iter().map(|&(_, value)| value).collect(),
                    group.rows.iter().map(|r| r.name.as_str()).collect(),
                )
            })
            .collect()
    }

    #[test]
    fn groups_by_one_label_ignore_the_others_and_put_monitors_without_it_last() {
        let rows = [
            row("z", &[("env", "prod")]),
            row("web", &[("team", "core"), ("env", "prod")]),
            row("api", &[("team", "core")]),
            row("db", &[("team", "data"), ("env", "dev")]),
        ];
        let team = Grouping::Label("team".to_owned());
        assert_eq!(
            names(&rows, &team),
            [(vec!["core"], vec!["api", "web"]), (vec!["data"], vec!["db"]), (vec![], vec!["z"])]
        );
    }

    #[test]
    fn a_view_selects_by_every_filter_and_round_trips_through_its_url() {
        let view = ListView {
            filters: vec!["team = core".parse().unwrap(), "env != \" a&b \"".parse().unwrap()],
            grouping: Grouping::Label("env".to_owned()),
        };
        let labels = |pairs: &[(&str, &str)]| -> Labels {
            pairs.iter().map(|&(k, v)| (k.to_owned(), v.to_owned())).collect()
        };
        assert!(view.selects(&labels(&[("team", "core")])));
        assert!(!view.selects(&labels(&[("team", "core"), ("env", " a&b ")])));
        assert!(!view.selects(&labels(&[])));
        assert_eq!(
            view.url(),
            "/?label=team%3D%22core%22&label=env%21%3D%22%20a%26b%20%22&group=env"
        );
        assert_eq!(ListView::default().url(), "/");
        let parsed: Matcher = filter_text(&view.filters[1]).parse().unwrap();
        assert_eq!(parsed, view.filters[1], "spaces survive the round trip");
        assert_eq!(view.without_filter(0).with_filter(view.filters[0].clone()).filters.len(), 2);
        assert_eq!(view.with_filter(view.filters[0].clone()), view, "no duplicate filter");
    }

    #[test]
    fn a_group_rolls_its_health_up() {
        let with = |health| Row { health, ..row("m", &[]) };
        let rollup = |rows: &[Row]| {
            let rows: Vec<&Row> = rows.iter().collect();
            rollup(&rows).into_string()
        };
        let html = rollup(&[with(Some(Health::Up)), with(Some(Health::Down))]);
        assert!(html.contains(r#"<span class="badge badge-down">Partial outage</span>"#), "{html}");
        assert!(html.contains("1/2 up"), "{html}");
        let html = rollup(&[with(Some(Health::Up)), with(Some(Health::Pending { attempt: 1 }))]);
        assert!(html.contains(r#"<span class="badge badge-pending">Degraded</span>"#), "{html}");
        let html = rollup(&[with(Some(Health::Up)), with(Some(Health::Paused))]);
        assert!(html.contains(r#"<span class="badge badge-up">All up</span>"#), "{html}");
        let html = rollup(&[with(None)]);
        assert!(html.contains(r#"<span class="badge badge-none">No data</span>"#), "{html}");
        assert!(html.contains("0/1 up"), "{html}");
    }

    #[test]
    fn pills_name_every_health() {
        assert_eq!(pill(None).1, "No data");
        assert_eq!(
            pill(Some(Health::Pending { attempt: 2 })),
            ("badge badge-pending", "Pending (2)".to_owned())
        );
        assert_eq!(pill(Some(Health::Down)).0, "badge badge-down");
    }

    #[test]
    fn numbers_are_formatted_for_people() {
        assert_eq!(format_latency(Duration::from_micros(400)), "<1 ms");
        assert_eq!(format_latency(Duration::from_millis(42)), "42 ms");
    }

    #[test]
    fn percent_is_rounded_down_and_never_reaches_100_from_below() {
        assert_eq!(format_percent(100.0), "100%");
        assert_eq!(format_percent(99.999), "99.99%");
        assert_eq!(format_percent(50.0), "50.00%");
        assert_eq!(format_percent(0.0), "0%");
        assert_eq!(format_percent(-1.0), "0%");
        // Every hundredth below 100 % reads below it, and a whole hundredth
        // is not printed one lower.
        for hundredths in 1..10_000 {
            let percent = f64::from(hundredths) / 100.0;
            let text = format_percent(percent);
            assert_ne!(text, "100%", "{percent}");
            let (whole, hundredth) = (hundredths / 100, hundredths % 100);
            assert_eq!(text, format!("{whole}.{hundredth:02}%"), "{percent}");
        }
        // One failed check in a hundred thousand: the last hundredth below 100 %.
        assert_eq!(format_percent(100.0 * f64::from(99_999_u32) / 100_000.0), "99.99%");
    }

    #[test]
    fn list_links_to_the_new_monitor_form() {
        let html = list(&[], &ListView::default(), &[], None, &[]).into_string();
        assert!(html.contains(r#"<a class="btn" href="/monitors/new">New monitor</a>"#), "{html}");
    }

    #[test]
    fn empty_list_says_so() {
        let html = list(&[], &ListView::default(), &[], None, &[]).into_string();
        assert!(html.contains("No monitors yet."), "{html}");
        assert!(html.contains(r#"href="/monitors/new">Add one</a>"#), "{html}");
        assert!(!html.contains("list-view"), "nothing to filter: {html}");
        assert!(html.contains(r#"sse-connect="/monitors/events""#), "{html}");
    }
}
