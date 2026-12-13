//! Maintenance windows: Alertmanager's silences, on a schedule.
//!
//! A [`Window`] has a name, label [`Matcher`]s and a [`Schedule`]: once,
//! between two instants, or recurring at a local time of day in an IANA time
//! zone, every day or on chosen weekdays, for a fixed length of time. A
//! window covers an alert's labels (a monitor's [`alert_labels`]) while all
//! its matchers match and its schedule is active; no matchers covers every
//! monitor.
//!
//! A recurring window starts at its local time as the time zone has it on
//! each day, so it follows daylight saving time: `02:00` in
//! `Europe/Lisbon` is 01:00 UTC in summer and 02:00 UTC in winter. A start
//! that falls in a gap (the clocks jump forward over it) moves forward by
//! the gap's length; one that occurs twice (the clocks go back) is the
//! first. The length is elapsed time, so a two-hour window lasts two hours
//! even across a change of offset.
//!
//! The scheduler moves a covered monitor into [`Health::Maintenance`], and
//! the dispatcher mutes the firing alerts a window covers.
//!
//! [`alert_labels`]: crate::alert_labels
//! [`Health::Maintenance`]: valycheck_core::Health::Maintenance

use std::error::Error;
use std::fmt;
use std::time::Duration;

use jiff::Timestamp;
use jiff::civil::{Date, DateTime, Time, Weekday};
use jiff::tz::TimeZone;
use serde::Deserialize;
use valycheck_core::{Interval, Labels};
use valycheck_store::StoredWindow;

use crate::group::later;
use crate::matcher::{Matcher, MatcherError};

/// The longest a recurring window may last: a week, so a weekly window
/// never overlaps its next run.
const MAX_LENGTH: Duration = Duration::from_hours(7 * 24);

/// The weekday names a recurring window takes, short and long, Monday
/// first.
const WEEKDAYS: [(&str, &str, Weekday); 7] = [
    ("mon", "monday", Weekday::Monday),
    ("tue", "tuesday", Weekday::Tuesday),
    ("wed", "wednesday", Weekday::Wednesday),
    ("thu", "thursday", Weekday::Thursday),
    ("fri", "friday", Weekday::Friday),
    ("sat", "saturday", Weekday::Saturday),
    ("sun", "sunday", Weekday::Sunday),
];

/// Why a maintenance window or its schedule was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum WindowError {
    /// The name is blank.
    BlankName,
    /// `end` is not after `start`.
    EndsBeforeStart {
        /// When it would start.
        start: Timestamp,
        /// When it would end.
        end: Timestamp,
    },
    /// A recurring window lasts longer than a week.
    TooLong(Interval),
    /// A stored matcher no longer parses.
    Matcher(MatcherError),
}

impl fmt::Display for WindowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BlankName => f.write_str("a maintenance window needs a name"),
            Self::EndsBeforeStart { start, end } => {
                write!(f, "the window ends ({end}) before it starts ({start})")
            }
            Self::TooLong(length) => write!(f, "duration {length} is longer than a week"),
            Self::Matcher(error) => fmt::Display::fmt(error, f),
        }
    }
}

impl Error for WindowError {}

/// One maintenance window.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "WindowDef")]
pub struct Window {
    name: String,
    matchers: Vec<Matcher>,
    schedule: Schedule,
}

impl Window {
    /// A window called `name` over the labels `matchers` match, from
    /// `start` until `end`.
    ///
    /// # Errors
    ///
    /// [`WindowError::BlankName`] when the name is blank, or
    /// [`WindowError::EndsBeforeStart`] when `end` is not after `start`.
    pub fn once(
        name: &str,
        matchers: Vec<Matcher>,
        start: Timestamp,
        end: Timestamp,
    ) -> Result<Self, WindowError> {
        Self::new(name, matchers, Schedule::once(start, end)?)
    }

    fn new(name: &str, matchers: Vec<Matcher>, schedule: Schedule) -> Result<Self, WindowError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(WindowError::BlankName);
        }
        Ok(Self { name: name.to_owned(), matchers, schedule })
    }

    /// A one-off window read back from storage.
    ///
    /// # Errors
    ///
    /// [`WindowError::Matcher`] when a stored matcher no longer parses, or
    /// the error of [`Window::once`].
    pub fn from_stored(stored: &StoredWindow) -> Result<Self, WindowError> {
        let matchers = stored
            .matchers
            .iter()
            .map(|m| m.parse())
            .collect::<Result<Vec<Matcher>, _>>()
            .map_err(WindowError::Matcher)?;
        Self::once(&stored.name, matchers, stored.starts_at, stored.ends_at)
    }

    /// The name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The conditions on labels; empty covers every monitor.
    #[must_use]
    pub fn matchers(&self) -> &[Matcher] {
        &self.matchers
    }

    /// When it is active.
    #[must_use]
    pub const fn schedule(&self) -> &Schedule {
        &self.schedule
    }

    /// Whether the window covers `labels` at `at`.
    #[must_use]
    pub fn covers(&self, labels: &Labels, at: Timestamp) -> bool {
        self.matchers.iter().all(|m| m.matches(labels)) && self.schedule.is_active(at)
    }
}

/// When a window is active.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Schedule {
    /// From `start` (included) until `end` (excluded).
    Once {
        /// When it starts.
        start: Timestamp,
        /// When it ends; after `start`.
        end: Timestamp,
    },
    /// Again and again, at a local time of day.
    Recurring(Recurrence),
}

impl Schedule {
    /// A one-off schedule.
    ///
    /// # Errors
    ///
    /// [`WindowError::EndsBeforeStart`] when `end` is not after `start`.
    pub fn once(start: Timestamp, end: Timestamp) -> Result<Self, WindowError> {
        if end <= start {
            return Err(WindowError::EndsBeforeStart { start, end });
        }
        Ok(Self::Once { start, end })
    }

    /// Whether the schedule is active at `at`.
    #[must_use]
    pub fn is_active(&self, at: Timestamp) -> bool {
        match self {
            Self::Once { start, end } => *start <= at && at < *end,
            Self::Recurring(recurrence) => recurrence.is_active(at),
        }
    }
}

impl fmt::Display for Schedule {
    /// Such as `2026-12-01T02:00:00Z to 2026-12-01T04:00:00Z` or
    /// `sat, sun at 02:00 for 2h (Europe/Lisbon)`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Once { start, end } => write!(f, "{start} to {end}"),
            Self::Recurring(recurrence) => recurrence.fmt(f),
        }
    }
}

/// A window that recurs at the local time `at` in `tz`, every day or on
/// `weekdays`, lasting `length` each time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recurrence {
    at: Time,
    length: Interval,
    tz: TimeZone,
    /// The days it starts on, sorted Monday first with no repeats; empty
    /// is every day.
    weekdays: Vec<Weekday>,
}

impl Recurrence {
    /// A recurrence starting at `at` local time in `tz` on `weekdays`
    /// (empty: every day), lasting `length`. The weekdays are kept sorted
    /// Monday first with repeats removed, so the same days in any order
    /// compare and display the same.
    ///
    /// # Errors
    ///
    /// [`WindowError::TooLong`] when `length` is longer than a week.
    pub fn new(
        at: Time,
        length: Interval,
        tz: TimeZone,
        weekdays: Vec<Weekday>,
    ) -> Result<Self, WindowError> {
        if length.as_duration() > MAX_LENGTH {
            return Err(WindowError::TooLong(length));
        }
        let mut weekdays = weekdays;
        weekdays.sort_by_key(|day| day.to_monday_one_offset());
        weekdays.dedup();
        Ok(Self { at, length, tz, weekdays })
    }

    fn starts_on(&self, day: Date) -> bool {
        self.weekdays.is_empty() || self.weekdays.contains(&day.weekday())
    }

    /// When the run starting on the local `day` starts; `None` past the
    /// edge of representable time.
    fn start_on(&self, day: Date) -> Option<Timestamp> {
        let local = DateTime::from_parts(day, self.at);
        local.to_zoned_datetime(self.tz.clone()).ok().map(|zoned| zoned.timestamp())
    }

    fn is_active(&self, at: Timestamp) -> bool {
        let length = self.length.as_duration();
        // A run that started on one of the last `length` days (rounded up,
        // plus a day of slack for offset changes) may still be on.
        let look_back = length.as_secs().div_ceil(24 * 3600).saturating_add(1);
        let mut day = at.to_zoned_datetime(self.tz.clone()).date();
        for _ in 0..=look_back {
            if self.starts_on(day)
                && let Some(start) = self.start_on(day)
                && start <= at
                && at < later(start, length)
            {
                return true;
            }
            match day.yesterday() {
                Ok(before) => day = before,
                Err(_) => break,
            }
        }
        false
    }
}

impl fmt::Display for Recurrence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.weekdays.is_empty() {
            f.write_str("every day")?;
        } else {
            let names: Vec<&str> = self
                .weekdays
                .iter()
                .filter_map(|day| WEEKDAYS.iter().find(|(_, _, d)| d == day).map(|(n, _, _)| *n))
                .collect();
            f.write_str(&names.join(", "))?;
        }
        let tz = self.tz.iana_name().unwrap_or("?");
        write!(f, " at {} for {} ({tz})", self.at.strftime("%H:%M"), self.length)
    }
}

/// The windows in force: `valycheck.toml`'s and the web UI's together.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Windows(Vec<Window>);

impl Windows {
    /// The first window covering `labels` at `at`, if any.
    #[must_use]
    pub fn covering(&self, labels: &Labels, at: Timestamp) -> Option<&Window> {
        self.0.iter().find(|w| w.covers(labels, at))
    }

    /// Every window, in order.
    pub fn iter(&self) -> std::slice::Iter<'_, Window> {
        self.0.iter()
    }

    /// Whether there is no window.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl FromIterator<Window> for Windows {
    fn from_iter<I: IntoIterator<Item = Window>>(iter: I) -> Self {
        Self(iter.into_iter().collect())
    }
}

impl<'a> IntoIterator for &'a Windows {
    type Item = &'a Window;
    type IntoIter = std::slice::Iter<'a, Window>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// A `[[maintenance]]` table as written: a name, optional `matchers`, and
/// exactly one of `once` and `recurring`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct WindowDef {
    name: String,
    #[serde(default)]
    matchers: Vec<Matcher>,
    once: Option<OnceDef>,
    recurring: Option<RecurringDef>,
}

/// `once = { start = "...", end = "..." }`, RFC 3339 with an offset.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct OnceDef {
    start: String,
    end: String,
}

/// `recurring = { at = "02:00", duration = "2h", timezone = "UTC", weekdays = [...] }`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RecurringDef {
    at: String,
    duration: Interval,
    timezone: String,
    #[serde(default)]
    weekdays: Vec<String>,
}

fn instant(field: &str, text: &str) -> Result<Timestamp, String> {
    text.parse().map_err(|e| {
        format!("{field} `{text}` is not a time with an offset, such as 2026-12-01T02:00:00Z ({e})")
    })
}

fn weekday(name: &str) -> Result<Weekday, String> {
    let lower = name.trim().to_ascii_lowercase();
    WEEKDAYS
        .iter()
        .find(|(short, long, _)| lower == *short || lower == *long)
        .map(|(_, _, day)| *day)
        .ok_or_else(|| format!("`{name}` is not a weekday (mon, tue, ... or monday, ...)"))
}

impl TryFrom<RecurringDef> for Recurrence {
    type Error = String;

    fn try_from(def: RecurringDef) -> Result<Self, Self::Error> {
        let at: Time = def
            .at
            .parse()
            .map_err(|e| format!("at `{}` is not a time of day such as 02:00 ({e})", def.at))?;
        let tz = TimeZone::get(&def.timezone)
            .map_err(|e| format!("timezone `{}` is unknown ({e})", def.timezone))?;
        // `Recurrence::new` sorts the days and drops repeats.
        let weekdays = def.weekdays.iter().map(|name| weekday(name)).collect::<Result<_, _>>()?;
        Self::new(at, def.duration, tz, weekdays).map_err(|e| e.to_string())
    }
}

impl TryFrom<WindowDef> for Window {
    type Error = String;

    fn try_from(def: WindowDef) -> Result<Self, Self::Error> {
        let fail = |why: String| format!("maintenance window `{}`: {why}", def.name);
        let schedule = match (def.once, def.recurring) {
            (Some(once), None) => {
                let start = instant("start", &once.start).map_err(fail)?;
                let end = instant("end", &once.end).map_err(fail)?;
                Schedule::once(start, end).map_err(|e| fail(e.to_string()))?
            }
            (None, Some(recurring)) => {
                Schedule::Recurring(Recurrence::try_from(recurring).map_err(fail)?)
            }
            _ => return Err(fail("set exactly one of `once` and `recurring`".to_owned())),
        };
        Self::new(&def.name, def.matchers, schedule).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MatchOp, test_support::labels};

    fn window(toml: &str) -> Result<Window, String> {
        toml::from_str(toml).map_err(|e| e.to_string())
    }

    #[test]
    fn a_recurrence_keeps_its_days_sorted_monday_first_without_repeats() {
        use Weekday::{Monday, Sunday};
        let recurrence = |days: Vec<Weekday>| {
            Recurrence::new("02:00".parse().unwrap(), "2h".parse().unwrap(), TimeZone::UTC, days)
                .unwrap()
        };
        let given = recurrence(vec![Sunday, Monday, Monday]);
        let sorted = recurrence(vec![Monday, Sunday]);
        assert_eq!(given, sorted);
        assert_eq!(given.to_string(), sorted.to_string());
        assert!(given.to_string().starts_with("mon, sun at 02:00"), "{given}");
        // The same days read from the config build the same value.
        let configured = window(
            r#"name = "weekly"
recurring = { at = "02:00", duration = "2h", timezone = "UTC", weekdays = ["sun", "monday", "mon"] }"#,
        )
        .unwrap();
        assert_eq!(configured.schedule(), &Schedule::Recurring(given));
    }

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    /// Whether `window` is active at each of `times`.
    fn active(window: &Window, times: &[&str]) -> Vec<bool> {
        times.iter().map(|t| window.schedule().is_active(at(t))).collect()
    }

    #[test]
    fn a_one_off_window_covers_matching_labels_from_start_until_end() {
        let w = window(
            r#"name = "db upgrade"
matchers = ["team = db"]
once = { start = "2026-12-01T02:00:00Z", end = "2026-12-01T04:00:00+00:00" }"#,
        )
        .unwrap();
        let db = labels(&[("team", "db")]);
        assert!(w.covers(&db, at("2026-12-01T02:00:00Z")));
        assert!(w.covers(&db, at("2026-12-01T03:59:59Z")));
        assert!(!w.covers(&db, at("2026-12-01T04:00:00Z")));
        assert!(!w.covers(&db, at("2026-12-01T01:59:59Z")));
        assert!(!w.covers(&labels(&[("team", "web")]), at("2026-12-01T03:00:00Z")));
        assert_eq!(w.schedule().to_string(), "2026-12-01T02:00:00Z to 2026-12-01T04:00:00Z");
    }

    #[test]
    fn without_matchers_a_window_covers_every_monitor() {
        let w = Window::once("all", Vec::new(), at("2026-01-01T00:00Z"), at("2026-01-02T00:00Z"))
            .unwrap();
        assert!(w.covers(&labels(&[]), at("2026-01-01T12:00Z")));
        let windows: Windows = std::iter::once(w).collect();
        assert_eq!(windows.covering(&labels(&[]), at("2026-01-01T12:00Z")).unwrap().name(), "all");
        assert!(windows.covering(&labels(&[]), at("2026-01-03T12:00Z")).is_none());
    }

    #[test]
    fn windows_iterate_in_order_and_say_whether_they_hold_none() {
        let (start, end) = (at("2026-01-01T00:00Z"), at("2026-01-02T00:00Z"));
        let windows: Windows = ["first", "second"]
            .into_iter()
            .map(|name| Window::once(name, Vec::new(), start, end).unwrap())
            .collect();
        let by_iter: Vec<String> = windows.iter().map(|w| w.name().to_owned()).collect();
        assert_eq!(by_iter, ["first", "second"]);
        let mut by_ref = Vec::new();
        for window in &windows {
            by_ref.push(window.name().to_owned());
        }
        assert_eq!(by_ref, ["first", "second"]);
        assert!(Windows::default().is_empty());
        assert!(!windows.is_empty());
    }

    /// A window every day at `time` for `length` in New York, where in
    /// 2026 the clocks go forward at 02:00 on March 8 and back at 02:00 on
    /// November 1.
    fn new_york(time: &str, length: &str) -> Window {
        window(&format!(
            "name = \"nightly\"\nrecurring = {{ at = \"{time}\", duration = \"{length}\", \
             timezone = \"America/New_York\" }}"
        ))
        .unwrap()
    }

    #[test]
    fn a_recurring_window_keeps_its_local_time_across_dst() {
        let w = new_york("09:00", "1h");
        // 09:00 EST is 14:00 UTC; 09:00 EDT is 13:00 UTC.
        assert_eq!(
            active(&w, &["2026-03-07T14:00Z", "2026-03-07T13:30Z", "2026-03-07T14:59Z"]),
            [true, false, true]
        );
        assert_eq!(
            active(&w, &["2026-03-09T13:00Z", "2026-03-09T13:59Z", "2026-03-09T14:00Z"]),
            [true, true, false]
        );
        // And back on November 1.
        assert_eq!(
            active(&w, &["2026-10-31T13:00Z", "2026-11-02T13:00Z", "2026-11-02T14:00Z"]),
            [true, false, true]
        );
    }

    #[test]
    fn a_start_skipped_by_spring_forward_moves_forward_by_the_gap() {
        // 02:30 does not exist on March 8: the run starts at 03:30 EDT
        // (07:30 UTC) and still lasts an hour.
        let w = new_york("02:30", "1h");
        assert_eq!(
            active(
                &w,
                &[
                    "2026-03-08T07:29Z",
                    "2026-03-08T07:30Z",
                    "2026-03-08T08:29Z",
                    "2026-03-08T08:30Z"
                ]
            ),
            [false, true, true, false]
        );
        // The day before, 02:30 EST is 07:30 UTC; the day after, 02:30 EDT
        // is 06:30 UTC.
        assert_eq!(
            active(&w, &["2026-03-07T07:30Z", "2026-03-09T06:30Z", "2026-03-09T07:30Z"]),
            [true, true, false]
        );
    }

    #[test]
    fn a_start_repeated_by_fall_back_runs_once_from_the_first() {
        // 01:30 happens twice on November 1: first as EDT (05:30 UTC), then
        // as EST (06:30 UTC). The window runs once, from the first.
        let w = new_york("01:30", "30m");
        assert_eq!(
            active(
                &w,
                &[
                    "2026-11-01T05:30Z",
                    "2026-11-01T05:59Z",
                    "2026-11-01T06:00Z",
                    "2026-11-01T06:30Z"
                ]
            ),
            [true, true, false, false]
        );
    }

    #[test]
    fn a_window_lasts_elapsed_time_across_a_change_of_offset() {
        // From 00:00 EDT (04:00 UTC) on November 1 for 3 hours: until 07:00
        // UTC, which reads 02:00 EST, not 03:00.
        let w = new_york("00:00", "3h");
        assert_eq!(active(&w, &["2026-11-01T06:59Z", "2026-11-01T07:00Z"]), [true, false]);
    }

    #[test]
    fn weekdays_pick_the_days_a_run_starts_and_a_run_may_cross_midnight() {
        let w = window(
            r#"name = "weekend"
recurring = { at = "22:00", duration = "4h", timezone = "UTC", weekdays = ["Sun", "saturday", "sat"] }"#,
        )
        .unwrap();
        // 2026-12-05 is a Saturday.
        assert_eq!(
            active(
                &w,
                &[
                    "2026-12-04T23:00Z", // Friday night
                    "2026-12-05T23:00Z", // Saturday night
                    "2026-12-06T01:59Z", // ...past midnight, into Sunday
                    "2026-12-06T23:00Z", // Sunday night
                    "2026-12-07T01:00Z", // ...into Monday
                    "2026-12-07T23:00Z", // Monday night
                ]
            ),
            [false, true, true, true, true, false]
        );
        assert_eq!(w.schedule().to_string(), "sat, sun at 22:00 for 4h (UTC)");
    }

    #[test]
    fn invalid_windows_get_a_pointed_error() {
        for (toml, needle) in [
            ("name = \"x\"", "exactly one of"),
            (
                "name = \"x\"\nonce = { start = \"2026-01-02T00:00Z\", end = \"2026-01-01T00:00Z\" }",
                "ends",
            ),
            (
                "name = \"x\"\nonce = { start = \"2026-01-02T00:00\", end = \"2026-01-03T00:00Z\" }",
                "offset",
            ),
            (
                "name = \" \"\nonce = { start = \"2026-01-01T00:00Z\", end = \"2026-01-02T00:00Z\" }",
                "needs a name",
            ),
            (
                "name = \"x\"\nrecurring = { at = \"02:00\", duration = \"1h\", timezone = \"Mars/Olympus\" }",
                "timezone `Mars/Olympus` is unknown",
            ),
            (
                "name = \"x\"\nrecurring = { at = \"25:00\", duration = \"1h\", timezone = \"UTC\" }",
                "time of day",
            ),
            (
                "name = \"x\"\nrecurring = { at = \"02:00\", duration = \"200h\", timezone = \"UTC\" }",
                "longer than a week",
            ),
            (
                "name = \"x\"\nrecurring = { at = \"02:00\", duration = \"1h\", timezone = \"UTC\", weekdays = [\"funday\"] }",
                "not a weekday",
            ),
            (
                "name = \"x\"\nmatchers = [\"a =~ b\"]\nonce = { start = \"2026-01-01T00:00Z\", end = \"2026-01-02T00:00Z\" }",
                "regular expressions",
            ),
            ("name = \"x\"\nwhen = 1", "unknown field"),
        ] {
            let err = window(toml).unwrap_err();
            assert!(err.contains(needle), "{toml}: {err}");
        }
    }

    #[test]
    fn a_stored_window_round_trips_its_matchers() {
        let matcher: Matcher = "team != \"core team\"".parse().unwrap();
        let stored = StoredWindow {
            name: "upgrade".into(),
            matchers: vec![matcher.to_string()],
            starts_at: at("2026-01-01T00:00Z"),
            ends_at: at("2026-01-01T01:00Z"),
        };
        let w = Window::from_stored(&stored).unwrap();
        assert_eq!(w.matchers(), [matcher]);
        // A quote, a backslash and an operator in a quoted value survive.
        let matcher = Matcher::new("team", MatchOp::Equal, r#"say "hi" \ a!=b"#).unwrap();
        let quoted = StoredWindow { matchers: vec![matcher.to_string()], ..stored.clone() };
        assert_eq!(Window::from_stored(&quoted).unwrap().matchers(), [matcher]);
        // A value an older build stored with `{:?}` reads back as it was.
        let legacy = StoredWindow { matchers: vec![r#"team="a\"b""#.into()], ..stored.clone() };
        assert_eq!(Window::from_stored(&legacy).unwrap().matchers()[0].value(), r#"a"b"#);
        assert_eq!(
            Window::from_stored(&StoredWindow { matchers: vec!["bad".into()], ..stored }),
            Err(WindowError::Matcher(MatcherError::MissingOperator("bad".to_owned())))
        );
    }
}
