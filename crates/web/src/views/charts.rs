//! Server-rendered SVG charts over rollup buckets: an uptime bar strip and a
//! response-time sparkline. No JavaScript: tooltips are SVG `<title>`
//! elements, which browsers show on hover.
//!
//! Each chart is a standalone `<svg>` with its own `xmlns` and `fill`
//! attributes, so the same markup works inline in a page, as a status-page
//! fragment and as an image (badges). Every element is closed explicitly
//! (`rect {}` rather than maud's void `rect;`), which keeps the output
//! well-formed XML. A page stylesheet can restyle the marks through their
//! classes, since CSS wins over presentation attributes.

use std::fmt::Write as _;
use std::time::Duration;

use jiff::Timestamp;
use maud::{Markup, html};
use valycheck_core::Rollup;

use super::{format_minute, monitors::format_percent};

const SVG_NS: &str = "http://www.w3.org/2000/svg";

/// Width of one uptime bar, in SVG user units. A hairline gap between bars
/// keeps the hours apart while the day reads as one band.
const BAR_WIDTH: u32 = 5;
/// Space between two uptime bars.
const BAR_GAP: u32 = 1;
/// Height of the uptime bar strip.
const BAR_HEIGHT: u32 = 28;
/// Horizontal distance between two sparkline points.
const SPARK_STEP: u32 = 8;
/// Height of the sparkline.
const SPARK_HEIGHT: u32 = 40;
/// Vertical padding inside the sparkline, so the line's stroke is not cut.
const SPARK_PAD: f64 = 2.0;

/// One span of time on a chart: when it starts and what its beats add up to.
///
/// A span with no beats at all is a gap (no data); the caller passes one
/// bucket per span, gaps included, so the charts' x axis is time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bucket {
    /// When the span starts.
    pub start: Timestamp,
    /// The aggregate of the span's beats.
    pub rollup: Rollup,
}

/// What one uptime bar shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BarStatus {
    /// Every counted check passed.
    Up,
    /// Some counted checks failed.
    Degraded,
    /// Every counted check failed.
    Down,
    /// Only beats in maintenance or while paused.
    Maintenance,
    /// No beats.
    NoData,
}

impl BarStatus {
    fn of(rollup: &Rollup) -> Self {
        match (rollup.up, rollup.down) {
            (0, 0) if rollup.excluded > 0 => Self::Maintenance,
            (0, 0) => Self::NoData,
            (_, 0) => Self::Up,
            (0, _) => Self::Down,
            _ => Self::Degraded,
        }
    }

    const fn class(self) -> &'static str {
        match self {
            Self::Up => "bar bar-up",
            Self::Degraded => "bar bar-degraded",
            Self::Down => "bar bar-down",
            Self::Maintenance => "bar bar-maintenance",
            Self::NoData => "bar bar-none",
        }
    }

    /// The colours of the light theme. A page's stylesheet replaces them
    /// through the classes; a badge image, which loads none, keeps them.
    const fn fill(self) -> &'static str {
        match self {
            Self::Up => "#1f8a4c",
            Self::Degraded => "#b7791f",
            Self::Down => "#c62f2f",
            Self::Maintenance => "#2f6fdb",
            Self::NoData => "#d8dde2",
        }
    }
}

/// The uptime bar strip: one bar per bucket, oldest first, coloured by how
/// its checks went, with the span and its uptime as the bar's tooltip.
#[must_use]
pub fn uptime_bars(buckets: &[Bucket]) -> Markup {
    let width = u32::try_from(buckets.len())
        .unwrap_or(u32::MAX)
        .saturating_mul(BAR_WIDTH.saturating_add(BAR_GAP))
        .saturating_sub(BAR_GAP);
    let label = uptime_label(buckets);
    html! {
        svg xmlns=(SVG_NS) class="uptime-bars" role="img" aria-label=(label)
            width=(width) height=(BAR_HEIGHT) viewBox={ "0 0 " (width) " " (BAR_HEIGHT) } {
            title { (label) }
            @for (x, bucket) in bar_offsets().zip(buckets) {
                @let status = BarStatus::of(&bucket.rollup);
                rect class=(status.class()) fill=(status.fill()) x=(x) y="0"
                    width=(BAR_WIDTH) height=(BAR_HEIGHT) rx="1" {
                    title { (bar_tooltip(bucket, status)) }
                }
            }
        }
    }
}

/// The x of each bar, left to right.
fn bar_offsets() -> impl Iterator<Item = u32> {
    (0..).map(|i: u32| i.saturating_mul(BAR_WIDTH.saturating_add(BAR_GAP)))
}

/// The strip's accessible name: the uptime over all the buckets.
fn uptime_label(buckets: &[Bucket]) -> String {
    let mut total = Rollup::default();
    for bucket in buckets {
        total.merge(&bucket.rollup);
    }
    total.uptime_percent().map_or_else(
        || "Uptime: no data".to_owned(),
        |percent| format!("Uptime {}", format_percent(percent)),
    )
}

fn bar_tooltip(bucket: &Bucket, status: BarStatus) -> String {
    let start = format_minute(bucket.start);
    let r = &bucket.rollup;
    match status {
        BarStatus::NoData => format!("{start}: no data"),
        BarStatus::Maintenance => format!("{start}: maintenance or paused"),
        BarStatus::Up | BarStatus::Degraded | BarStatus::Down => {
            let percent = r.uptime_percent().map_or_else(String::new, format_percent);
            let checks = u64::from(r.up).saturating_add(u64::from(r.down));
            format!("{start}: {percent} up ({} of {checks} checks)", r.up)
        }
    }
}

/// The response-time sparkline: the mean latency of each bucket's up beats.
///
/// Points run oldest first, scaled so the slowest bucket touches the top. A bucket with
/// no latency breaks the line; a point with no neighbour is drawn as a dot.
#[must_use]
pub fn sparkline(buckets: &[Bucket]) -> Markup {
    let width = u32::try_from(buckets.len()).unwrap_or(u32::MAX).saturating_mul(SPARK_STEP);
    let points: Vec<Option<f64>> =
        buckets.iter().map(|b| b.rollup.avg_latency().map(millis)).collect();
    let max = points.iter().flatten().copied().fold(0.0_f64, f64::max);
    let label = sparkline_label(&points, max);
    let plot = Plot { max };
    let segments = segments(&points);
    html! {
        svg xmlns=(SVG_NS) class="sparkline" role="img" aria-label=(label)
            width=(width) height=(SPARK_HEIGHT) viewBox={ "0 0 " (width) " " (SPARK_HEIGHT) } {
            title { (label) }
            @for segment in &segments {
                @if let [(i, ms)] = segment.as_slice() {
                    circle class="spark-dot" fill="#2f6fdb" cx=(Plot::x(*i)) cy=(plot.y(*ms))
                        r="1.5" {}
                } @else {
                    path class="spark-line" fill="none" stroke="#2f6fdb" stroke-width="1.5"
                        stroke-linejoin="round" stroke-linecap="round" d=(plot.path(segment)) {}
                }
            }
        }
    }
}

/// Where a sparkline's points go.
struct Plot {
    /// The largest latency, in milliseconds; it maps to the top.
    max: f64,
}

impl Plot {
    /// The centre of the `i`th bucket's column.
    fn x(i: u32) -> String {
        let step = f64::from(SPARK_STEP);
        format_coord(f64::from(i).mul_add(step, step / 2.0))
    }

    fn y(&self, ms: f64) -> String {
        let height = 2.0_f64.mul_add(-SPARK_PAD, f64::from(SPARK_HEIGHT));
        let fraction = if self.max > 0.0 { ms / self.max } else { 0.0 };
        format_coord(height.mul_add(1.0 - fraction, SPARK_PAD))
    }

    fn path(&self, segment: &[(u32, f64)]) -> String {
        let mut d = String::new();
        for (n, (i, ms)) in segment.iter().enumerate() {
            let command = if n == 0 { 'M' } else { 'L' };
            let _ = write!(
                d,
                "{}{command}{} {}",
                if n == 0 { "" } else { " " },
                Self::x(*i),
                self.y(*ms)
            );
        }
        d
    }
}

/// Runs of consecutive buckets that have a latency, each point as its bucket
/// index and value.
fn segments(points: &[Option<f64>]) -> Vec<Vec<(u32, f64)>> {
    let mut out: Vec<Vec<(u32, f64)>> = Vec::new();
    let mut current = Vec::new();
    for (i, point) in (0..).zip(points) {
        match point {
            Some(ms) => current.push((i, *ms)),
            None if !current.is_empty() => out.push(std::mem::take(&mut current)),
            None => {}
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

fn sparkline_label(points: &[Option<f64>], max: f64) -> String {
    let measured: Vec<f64> = points.iter().flatten().copied().collect();
    if measured.is_empty() {
        return "Response time: no data".to_owned();
    }
    let mean =
        measured.iter().sum::<f64>() / f64::from(u32::try_from(measured.len()).unwrap_or(u32::MAX));
    format!("Response time: mean {mean:.0} ms, slowest {max:.0} ms")
}

fn millis(latency: Duration) -> f64 {
    latency.as_secs_f64() * 1000.0
}

/// A coordinate with at most one decimal and no trailing `.0`.
fn format_coord(value: f64) -> String {
    let text = format!("{value:.1}");
    match text.strip_suffix(".0") {
        Some(whole) => whole.to_owned(),
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use jiff::{Timestamp, ToSpan as _};
    use valycheck_core::{LatencyHistogram, Rollup};

    use super::{Bucket, sparkline, uptime_bars};

    const START: &str = "2026-11-29T10:00:00Z";

    /// A bucket of `up` passing checks of `latency_ms` each, `down`
    /// failures and `excluded` beats in maintenance.
    fn rollup(up: u32, down: u32, excluded: u32, latency_ms: u64) -> Rollup {
        let mut latency = LatencyHistogram::default();
        let each = Duration::from_millis(latency_ms);
        for _ in 0..up {
            latency.record(each);
        }
        Rollup { up, down, excluded, latency_total: each.saturating_mul(up), latency }
    }

    /// One bucket per rollup, an hour apart.
    fn buckets(rollups: &[Rollup]) -> Vec<Bucket> {
        let start: Timestamp = START.parse().unwrap();
        (0..)
            .zip(rollups)
            .map(|(i, &rollup)| Bucket {
                start: start.checked_add(i64::from(i).hours()).unwrap(),
                rollup,
            })
            .collect()
    }

    fn all_up() -> Vec<Bucket> {
        buckets(&[rollup(60, 0, 0, 120), rollup(60, 0, 0, 80), rollup(60, 0, 0, 200)])
    }

    fn mixed() -> Vec<Bucket> {
        buckets(&[
            rollup(60, 0, 0, 100),
            rollup(57, 3, 0, 250),
            rollup(0, 60, 0, 0),
            rollup(0, 0, 60, 0),
            rollup(60, 0, 0, 90),
        ])
    }

    /// Gaps: buckets with no beats, including a lone point between two.
    fn gaps() -> Vec<Bucket> {
        let none = Rollup::default();
        buckets(&[
            rollup(60, 0, 0, 100),
            rollup(60, 0, 0, 140),
            none,
            rollup(60, 0, 0, 300),
            none,
            none,
            rollup(30, 0, 0, 60),
            rollup(60, 0, 0, 80),
        ])
    }

    /// Both charts of `buckets`, one tag per line, after checking each is a
    /// well-formed SVG document.
    fn render(buckets: &[Bucket]) -> String {
        [uptime_bars(buckets), sparkline(buckets)]
            .into_iter()
            .map(|chart| {
                let svg = chart.into_string();
                assert_valid_svg(&svg);
                svg.replace("><", ">\n<")
            })
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    /// Parses `svg` as XML: it must be well-formed, with an `svg` root in
    /// the SVG namespace whose width and height are numbers.
    fn assert_valid_svg(svg: &str) {
        let doc = roxmltree::Document::parse(svg).unwrap_or_else(|e| panic!("{e}:\n{svg}"));
        let root = doc.root_element();
        assert_eq!(root.tag_name().name(), "svg", "{svg}");
        assert_eq!(root.tag_name().namespace(), Some(super::SVG_NS), "{svg}");
        for attr in ["width", "height"] {
            let value = root.attribute(attr).unwrap_or_else(|| panic!("no {attr}: {svg}"));
            value.parse::<u32>().unwrap_or_else(|e| panic!("{attr}={value}: {e}"));
        }
        for node in doc.descendants().filter(|n| n.has_tag_name((super::SVG_NS, "title"))) {
            assert!(node.text().is_some_and(|t| !t.is_empty()), "empty title: {svg}");
        }
    }

    #[test]
    fn charts_empty() {
        insta::assert_snapshot!(render(&[]));
    }

    #[test]
    fn charts_all_up() {
        insta::assert_snapshot!(render(&all_up()));
    }

    #[test]
    fn charts_mixed() {
        insta::assert_snapshot!(render(&mixed()));
    }

    #[test]
    fn charts_gaps() {
        insta::assert_snapshot!(render(&gaps()));
    }

    #[test]
    fn one_bar_per_bucket_with_a_tooltip_each() {
        let svg = uptime_bars(&mixed()).into_string();
        let doc = roxmltree::Document::parse(&svg).unwrap();
        let bars: Vec<_> = doc.descendants().filter(|n| n.has_tag_name("rect")).collect();
        assert_eq!(bars.len(), 5);
        let tips: Vec<_> = bars
            .iter()
            .map(|bar| bar.first_element_child().and_then(|t| t.text()).unwrap())
            .collect();
        assert_eq!(tips[1], "2026-11-29 11:00 UTC: 95.00% up (57 of 60 checks)");
        assert_eq!(tips[3], "2026-11-29 13:00 UTC: maintenance or paused");
    }

    #[test]
    fn one_failed_check_never_reads_as_100_percent() {
        let almost_all_up = Rollup { up: 99_999, down: 1, ..Rollup::default() };
        let svg = uptime_bars(&buckets(&[almost_all_up])).into_string();
        let doc = roxmltree::Document::parse(&svg).unwrap();
        let strip = doc.root_element();
        let label = strip.attribute("aria-label").unwrap();
        assert_eq!(label, "Uptime 99.99%");
        assert_eq!(strip.first_element_child().unwrap().text(), Some(label));
        let bar = strip.descendants().find(|n| n.has_tag_name("rect")).unwrap();
        let tooltip = bar.first_element_child().unwrap().text().unwrap();
        assert_eq!(tooltip, "2026-11-29 10:00 UTC: 99.99% up (99999 of 100000 checks)");
        // The tooltip's check count ends in 100, so the percentage is what
        // is read: none of them may be 100 %.
        assert!(!svg.contains("100%"), "{svg}");
    }

    #[test]
    fn sparkline_breaks_at_gaps() {
        let svg = sparkline(&gaps()).into_string();
        let doc = roxmltree::Document::parse(&svg).unwrap();
        assert_eq!(doc.descendants().filter(|n| n.has_tag_name("path")).count(), 2);
        assert_eq!(doc.descendants().filter(|n| n.has_tag_name("circle")).count(), 1);
    }
}
