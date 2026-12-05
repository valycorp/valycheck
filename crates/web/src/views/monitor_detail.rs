//! The monitor detail page: current health, uptime bars and a response-time
//! sparkline over a chosen range, and the recent beats, a page at a time.
//!
//! The page subscribes to the event stream of its monitor: a [`STATUS_EVENT`]
//! replaces the status block and a [`BEAT_EVENT`] adds a row to the top of
//! the first page of beats. The range switch and the pager are links that
//! htmx turns into fragment loads; without JavaScript they load the page.

use jiff::Timestamp;
use maud::{Markup, html};
use valycheck_core::{Beat, Check, Health, Monitor, MonitorId, Rollup, Verdict};

use super::charts::{Bucket, sparkline, uptime_bars};
use super::layout;
use super::monitor_form::monitor_path;
use super::monitors::{EVENTS_URL, format_latency, format_percent, pill};
use crate::detail::Range;

/// The SSE event that carries the status block.
pub(crate) const STATUS_EVENT: &str = "status";
/// The SSE event that carries a new row of the beats table.
pub(crate) const BEAT_EVENT: &str = "beat";

/// Seconds in a day, for the days left on a certificate.
const DAY_S: i64 = 86_400;

/// A monitor's health and latest beat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Current {
    /// Its health; `None` before its first check.
    pub health: Option<Health>,
    /// Its latest beat.
    pub latest: Option<Beat>,
}

/// The charts of one range.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Charts {
    /// The range shown.
    pub range: Range,
    /// One bucket per bar, oldest first, gaps included.
    pub bars: Vec<Bucket>,
}

/// One page of the beats table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BeatsPage {
    /// The beats, newest first.
    pub beats: Vec<Beat>,
    /// Which page, from 1.
    pub page: u32,
    /// Whether there is an older page.
    pub older: bool,
}

/// Everything the page shows.
#[derive(Debug)]
pub(crate) struct Detail<'a> {
    pub monitor: &'a Monitor,
    pub current: &'a Current,
    pub charts: &'a Charts,
    pub beats: &'a BeatsPage,
    /// When the page is rendered, for the days left on a certificate.
    pub now: Timestamp,
}

/// The monitor's path segment, percent-encoded, for a query string.
fn encoded_id(id: &MonitorId) -> String {
    let path = monitor_path(id);
    path.strip_prefix("/monitors/").unwrap_or(&path).to_owned()
}

/// Where the detail page of `id` streams from.
pub(crate) fn events_url(id: &MonitorId) -> String {
    format!("{EVENTS_URL}?monitor={}", encoded_id(id))
}

/// The detail page.
#[must_use]
pub(crate) fn page(detail: &Detail<'_>) -> Markup {
    let monitor = detail.monitor;
    let path = monitor_path(&monitor.id);
    let content = html! {
        article.monitor-detail hx-ext="sse" sse-connect=(events_url(&monitor.id)) {
            header.detail-header {
                h1 { (monitor.name()) }
                a.btn href={ (path) "/edit" } data-variant="outline" { "Edit" }
                p.meta {
                    span.badge data-variant="outline" { (monitor.check.kind()) }
                    @for (key, value) in monitor.labels() {
                        " "
                        span.badge data-variant="outline" { (key) "=" (value) }
                    }
                }
            }
            section #status .detail-status .card sse-swap=(STATUS_EVENT) {
                (status(monitor, detail.current, detail.now))
            }
            (charts(&monitor.id, detail.charts))
            (beats(&monitor.id, detail.beats))
        }
    };
    layout::page(monitor.name(), None, &content)
}

/// The status block's content: health, last check, latency and, for an HTTP
/// monitor, when its certificate expires.
#[must_use]
pub(crate) fn status(monitor: &Monitor, current: &Current, now: Timestamp) -> Markup {
    let (class, text) = pill(current.health);
    let latest = current.latest.as_ref();
    html! {
        dl.stats {
            div { dt { "Status" } dd { span class=(class) { (text) } } }
            div {
                dt { "Last check" }
                dd { (latest.map_or_else(|| "–".to_owned(), |beat| format_time(beat.at))) }
            }
            div {
                dt { "Latency" }
                dd.num {
                    (latest.and_then(|b| b.outcome.latency).map_or_else(|| "–".to_owned(), format_latency))
                }
            }
            @if matches!(monitor.check, Check::Http(_)) {
                div {
                    dt { "Certificate" }
                    dd.cert { (cert(latest.and_then(|b| b.outcome.cert_expires_at), now)) }
                }
            }
        }
    }
}

/// When a certificate expires, and how long that is from `now`.
fn cert(expires: Option<Timestamp>, now: Timestamp) -> String {
    let Some(expires) = expires else { return "Not seen".to_owned() };
    let date = expires.strftime("%Y-%m-%d");
    let days = expires.as_second().saturating_sub(now.as_second()).div_euclid(DAY_S);
    match days {
        ..0 => format!("Expired on {date}"),
        0 => format!("Expires {date} (in less than a day)"),
        1 => format!("Expires {date} (in 1 day)"),
        days => format!("Expires {date} (in {days} days)"),
    }
}

/// The charts block: the range switch, the range's figures, the uptime bars
/// and the sparkline.
#[must_use]
pub(crate) fn charts(id: &MonitorId, charts: &Charts) -> Markup {
    let path = monitor_path(id);
    let mut total = Rollup::default();
    for bar in &charts.bars {
        total.merge(&bar.rollup);
    }
    html! {
        section #charts .detail-charts {
            nav.range-tabs aria-label="Range" {
                @for range in Range::ALL {
                    a href={ (path) "?range=" (range.param()) }
                        hx-get={ (path) "/charts?range=" (range.param()) }
                        hx-target="#charts" hx-swap="outerHTML"
                        aria-current=[(range == charts.range).then_some("page")] {
                        (range.param())
                    }
                }
            }
            dl.stats {
                div {
                    dt { "Uptime" }
                    dd.num { (total.uptime_percent().map_or_else(|| "–".to_owned(), format_percent)) }
                }
                div {
                    dt { "Mean latency" }
                    dd.num { (total.avg_latency().map_or_else(|| "–".to_owned(), format_latency)) }
                }
                div {
                    dt { "p95 latency" }
                    dd.num { (total.p95_latency().map_or_else(|| "–".to_owned(), format_latency)) }
                }
            }
            div.plot { (uptime_bars(&charts.bars)) }
            div.plot { (sparkline(&charts.bars)) }
        }
    }
}

/// The beats block: one page of the table and the pager. The first page's
/// rows grow with each beat the stream sends.
#[must_use]
pub(crate) fn beats(id: &MonitorId, page: &BeatsPage) -> Markup {
    let path = monitor_path(id);
    let first = page.page <= 1;
    let link = |to: u32| (format!("{path}?page={to}"), format!("{path}/beats?page={to}"));
    html! {
        section #beats .detail-beats {
            h2 { "Recent checks" }
            table.table {
                thead {
                    tr {
                        th scope="col" { "Time" }
                        th scope="col" { "Status" }
                        th scope="col" class="num" { "Latency" }
                        th scope="col" { "Message" }
                    }
                }
                tbody sse-swap=[first.then_some(BEAT_EVENT)] hx-swap=[first.then_some("afterbegin")] {
                    @for beat in &page.beats { (beat_row(beat)) }
                }
            }
            @if page.beats.is_empty() {
                p.hint { "No checks on this page." }
            }
            nav.pager aria-label="Pages" {
                @if !first {
                    @let (href, get) = link(page.page.saturating_sub(1));
                    a.btn href=(href) data-variant="outline" data-size="sm" hx-get=(get)
                        hx-target="#beats" hx-swap="outerHTML" { "Newer" }
                }
                span { "Page " (page.page) }
                @if page.older {
                    @let (href, get) = link(page.page.saturating_add(1));
                    a.btn href=(href) data-variant="outline" data-size="sm" hx-get=(get)
                        hx-target="#beats" hx-swap="outerHTML" { "Older" }
                }
            }
        }
    }
}

/// One row of the beats table.
#[must_use]
pub(crate) fn beat_row(beat: &Beat) -> Markup {
    let (class, text) = pill(Some(beat.health));
    html! {
        tr {
            td.time { (format_time(beat.at)) }
            td { span class=(class) { (text) } }
            td.num { (beat.outcome.latency.map_or_else(|| "–".to_owned(), format_latency)) }
            td.wrap {
                @if let Verdict::Down { reason } = &beat.outcome.verdict { (reason) }
            }
        }
    }
}

fn format_time(at: Timestamp) -> String {
    at.strftime("%Y-%m-%d %H:%M:%S UTC").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cert_counts_whole_days_left() {
        let now: Timestamp = "2026-11-29T12:00:00Z".parse().unwrap();
        let at = |s: &str| Some(s.parse::<Timestamp>().unwrap());
        assert_eq!(cert(None, now), "Not seen");
        assert_eq!(cert(at("2026-12-29T13:00:00Z"), now), "Expires 2026-12-29 (in 30 days)");
        assert_eq!(
            cert(at("2026-11-30T11:00:00Z"), now),
            "Expires 2026-11-30 (in less than a day)"
        );
        assert_eq!(cert(at("2026-11-30T12:00:00Z"), now), "Expires 2026-11-30 (in 1 day)");
        assert_eq!(cert(at("2026-11-29T11:00:00Z"), now), "Expired on 2026-11-29");
    }

    #[test]
    fn events_url_encodes_the_id() {
        assert_eq!(
            events_url(&MonitorId::new("my api/v2")),
            "/monitors/events?monitor=my%20api%2Fv2"
        );
    }
}
