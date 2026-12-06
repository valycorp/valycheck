//! The route tree: which receivers an alert goes to, and how it is grouped
//! and timed there.
//!
//! Matching follows Alertmanager. The top-level routes are tried in order;
//! a route matches when all its matchers do. A matching route hands the
//! alert to its child routes the same way, and handles it itself when none
//! of them matches. The first matching sibling wins, unless it sets
//! `continue = true`, in which case the next siblings are tried too. A route
//! with no matchers matches everything, so a last such route is the default.
//! An alert no route matches goes to no receiver and shows in the web UI only.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt::{self, Write};
use std::str::FromStr;
use std::time::Duration;

use serde::Deserialize;
use valycheck_core::{Interval, Labels};

/// How long a new group waits for more alerts before its first notification.
const DEFAULT_GROUP_WAIT: Duration = Duration::from_secs(30);
/// How long a group waits before notifying about a change.
const DEFAULT_GROUP_INTERVAL: Duration = Duration::from_mins(5);
/// How long a still-firing group waits before notifying again.
const DEFAULT_REPEAT: Duration = Duration::from_hours(4);
/// The shortest timing a route may set; less is a typo, not a policy.
const MIN_TIMING: Duration = Duration::from_secs(1);
/// The labels alerts are grouped by when no route says otherwise: one
/// notification thread per monitor and alert.
const DEFAULT_GROUP_BY: [&str; 2] = ["alertname", "monitor"];

/// How a [`Matcher`] compares a label with its value; ordered, so that
/// [`Matcher`]s can be sorted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MatchOp {
    /// `=`: the label equals the value.
    Equal,
    /// `!=`: the label differs from the value.
    NotEqual,
}

/// One condition on an alert's labels, written `name = value` or
/// `name != value`, the value optionally in double quotes.
///
/// As in Alertmanager, a missing label counts as the empty string, so
/// `env != "prod"` matches an alert with no `env` label and `env = ""`
/// matches only such alerts. Regular expressions (`=~`, `!~`) are not
/// supported.
///
/// Inside double quotes, `\"` is a quote and `\\` a backslash, so a
/// quoted value may hold any text, operators included. `Display` always
/// quotes the value and escapes it so, and parsing what it writes gives the
/// same matcher back: stored matchers keep their meaning.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(try_from = "String")]
pub struct Matcher {
    name: String,
    op: MatchOp,
    value: String,
}

/// A label name that is not ASCII letters, digits and `_`, or starts with
/// a digit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelNameError(String);

impl fmt::Display for LabelNameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "`{}` is not a valid label name", self.0)
    }
}

impl Error for LabelNameError {}

/// Why a matcher's text did not parse.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum MatcherError {
    /// No `=` or `!=` operator: the text, as given.
    MissingOperator(String),
    /// A regular expression operator (`=~`, `!~`), which is not
    /// supported: the text, as given.
    Regex(String),
    /// The name before the operator is not a label name.
    LabelName {
        /// The text, as given.
        input: String,
        /// Why the name was rejected.
        error: LabelNameError,
    },
}

impl fmt::Display for MatcherError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingOperator(input) => {
                write!(f, "invalid matcher `{input}`: expected `name = value` or `name != value`")
            }
            Self::Regex(input) => write!(
                f,
                "invalid matcher `{input}`: regular expressions (=~, !~) are not supported"
            ),
            // The label error is part of the message rather than a
            // `source`, so a chain printer does not show it twice.
            Self::LabelName { input, error } => write!(f, "invalid matcher `{input}`: {error}"),
        }
    }
}

impl Error for MatcherError {}

impl Matcher {
    /// The condition that label `name` compares with `value` by `op`.
    ///
    /// # Errors
    ///
    /// When `name` is not a valid label name.
    pub fn new(
        name: impl Into<String>,
        op: MatchOp,
        value: impl Into<String>,
    ) -> Result<Self, LabelNameError> {
        let name = name.into();
        if !is_label_name(&name) {
            return Err(LabelNameError(name));
        }
        Ok(Self { name, op, value: value.into() })
    }

    /// The label name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The comparison.
    #[must_use]
    pub const fn op(&self) -> MatchOp {
        self.op
    }

    /// The value compared with.
    #[must_use]
    pub fn value(&self) -> &str {
        &self.value
    }

    /// Whether `labels` satisfy this condition.
    #[must_use]
    pub fn matches(&self, labels: &Labels) -> bool {
        let actual = labels.get(&self.name).map_or("", String::as_str);
        match self.op {
            MatchOp::Equal => actual == self.value,
            MatchOp::NotEqual => actual != self.value,
        }
    }
}

impl fmt::Display for Matcher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let op = match self.op {
            MatchOp::Equal => "=",
            MatchOp::NotEqual => "!=",
        };
        write!(f, "{}{op}", self.name)?;
        write_quoted(f, &self.value)
    }
}

impl FromStr for Matcher {
    type Err = MatcherError;

    /// Parses `name = value`, `name != value` or either with the value in
    /// double quotes. The operator is the first `=`, `!` or `~`, none of
    /// which a label name holds, so the value may contain any of them.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let expected = || MatcherError::MissingOperator(s.to_owned());
        let at = s.find(['=', '!', '~']).ok_or_else(expected)?;
        let (name, rest) = s.split_at_checked(at).ok_or_else(expected)?;
        let (op, value) = if rest.starts_with("=~") || rest.starts_with("!~") {
            return Err(MatcherError::Regex(s.to_owned()));
        } else if let Some(value) = rest.strip_prefix("!=") {
            (MatchOp::NotEqual, value)
        } else if let Some(value) = rest.strip_prefix('=') {
            (MatchOp::Equal, value)
        } else {
            return Err(expected());
        };
        let value = value.trim();
        let value = match value.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
            Some(quoted) => unescape(quoted),
            None => value.to_owned(),
        };
        Self::new(name.trim(), op, value)
            .map_err(|error| MatcherError::LabelName { input: s.to_owned(), error })
    }
}

/// Writes `value` in double quotes, escaping `"` and `\` with a
/// backslash, `\n`, `\r` and `\t` as such and any other control character
/// as `\u{..}`. For printable ASCII this is what `{:?}` writes, but unlike
/// `Debug` it does not change with the toolchain's Unicode tables, so it
/// may be stored. [`unescape`] reads it back.
pub(crate) fn write_quoted(out: &mut impl Write, value: &str) -> fmt::Result {
    out.write_char('"')?;
    for c in value.chars() {
        match c {
            '"' => out.write_str("\\\"")?,
            '\\' => out.write_str("\\\\")?,
            '\n' => out.write_str("\\n")?,
            '\r' => out.write_str("\\r")?,
            '\t' => out.write_str("\\t")?,
            c if c.is_control() => write!(out, "\\u{{{:x}}}", u32::from(c))?,
            c => out.write_char(c)?,
        }
    }
    out.write_char('"')
}

/// The text between the quotes of a quoted value, its escapes undone: those
/// [`write_quoted`] writes, plus `\0` and `\'`, so a value an older
/// build wrote with `{:?}` reads back as it was. A backslash before
/// anything else is kept as written.
fn unescape(quoted: &str) -> String {
    let mut out = String::with_capacity(quoted.len());
    let mut chars = quoted.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('0') => out.push('\0'),
            Some(c @ ('"' | '\\' | '\'')) => out.push(c),
            Some('u') => match unicode_escape(chars.as_str()) {
                Some((c, after)) => {
                    out.push(c);
                    chars = after.chars();
                }
                None => out.push_str("\\u"),
            },
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// The character of a `{hex}` that starts `rest` (what follows `\u`),
/// and the text after it.
fn unicode_escape(rest: &str) -> Option<(char, &str)> {
    let (hex, after) = rest.strip_prefix('{')?.split_once('}')?;
    let c = u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)?;
    Some((c, after))
}

impl TryFrom<String> for Matcher {
    type Error = MatcherError;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        s.parse()
    }
}

/// Whether `name` is a label name: ASCII letters, digits and `_`, not
/// starting with a digit, as in Prometheus.
fn is_label_name(name: &str) -> bool {
    let mut chars = name.chars();
    let valid_start = chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
    valid_start && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Why [`RouteTree::new`] or [`Alerting::new`](crate::Alerting::new)
/// rejected the configuration. Routes are named by [`Route::path`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum AlertingError {
    /// Two receivers share this name.
    DuplicateReceiver(String),
    /// The route has no receiver, its own or a parent's.
    NoReceiver {
        /// The route.
        route: String,
    },
    /// The route names a receiver that does not exist.
    UnknownReceiver {
        /// The route.
        route: String,
        /// The name it gives.
        receiver: String,
    },
    /// The route uses an invalid label name in `match` or in `group_by`.
    InvalidLabelName {
        /// The route.
        route: String,
        /// The name.
        name: String,
        /// Whether the name is in `group_by`.
        in_group_by: bool,
    },
    /// A timing of the route is under the minimum of 1s.
    TimingTooShort {
        /// The route.
        route: String,
        /// `group_wait`, `group_interval` or `repeat`.
        setting: &'static str,
        /// What it is.
        value: Duration,
    },
    /// The route's `repeat` is shorter than its `group_interval`.
    RepeatBelowInterval {
        /// The route.
        route: String,
        /// Its `repeat`.
        repeat: Duration,
        /// Its `group_interval`.
        group_interval: Duration,
    },
    /// The route's `repeat` is not shorter than the `ends_after` of the
    /// Alertmanager receiver it reaches.
    RepeatNotBelowEndsAfter {
        /// The route.
        route: String,
        /// The receiver it reaches.
        receiver: String,
        /// The route's `repeat`.
        repeat: Duration,
        /// The receiver's `ends_after`.
        ends_after: Duration,
    },
}

impl fmt::Display for AlertingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateReceiver(name) => {
                write!(f, "receiver name `{name}` is used more than once")
            }
            Self::NoReceiver { route } => {
                write!(f, "route {route}: no receiver (set `receiver` here or on a parent route)")
            }
            Self::UnknownReceiver { route, receiver } => {
                write!(f, "route {route}: receiver `{receiver}` does not exist")
            }
            Self::InvalidLabelName { route, name, in_group_by } => {
                let field = if *in_group_by { "group_by: " } else { "" };
                write!(f, "route {route}: {field}`{name}` is not a valid label name")
            }
            Self::TimingTooShort { route, setting, value } => {
                write!(f, "route {route}: {setting} {value:?} is below the minimum of 1s")
            }
            Self::RepeatBelowInterval { route, repeat, group_interval } => write!(
                f,
                "route {route}: repeat {repeat:?} is shorter than group_interval {group_interval:?}"
            ),
            Self::RepeatNotBelowEndsAfter { route, receiver, repeat, ends_after } => write!(
                f,
                "route {route}: repeat {repeat:?} is not shorter than the ends_after {ends_after:?} of \
                 Alertmanager receiver `{receiver}`, which would resolve its alerts between repeats; \
                 lower `repeat` or raise the receiver's `ends_after`"
            ),
        }
    }
}

impl Error for AlertingError {}

/// When a route's notifications go out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Timing {
    /// How long a new group waits for more alerts before its first
    /// notification; 30s by default.
    pub group_wait: Duration,
    /// How long a group waits before notifying about a change; 5m by
    /// default.
    pub group_interval: Duration,
    /// How long a group that is still firing waits before notifying again;
    /// 4h by default. Never shorter than `group_interval`.
    pub repeat: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            group_wait: DEFAULT_GROUP_WAIT,
            group_interval: DEFAULT_GROUP_INTERVAL,
            repeat: DEFAULT_REPEAT,
        }
    }
}

/// A `[[route]]` table as written; [`RouteTree::new`] validates it.
///
/// `match` is a table of label equalities (`match = { env = "prod" }`) and
/// `matchers` a list of [`Matcher`] strings (`matchers = ["team != core"]`);
/// a route needs all of both. `receiver`, `group_by`, `group_wait`,
/// `group_interval` and `repeat` are inherited from the parent route when
/// unset. Child routes are `[[route.routes]]` tables.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RouteDef {
    #[serde(default, rename = "match")]
    equal: BTreeMap<String, String>,
    #[serde(default)]
    matchers: Vec<Matcher>,
    receiver: Option<String>,
    group_by: Option<Vec<String>>,
    group_wait: Option<Interval>,
    group_interval: Option<Interval>,
    repeat: Option<Interval>,
    #[serde(default, rename = "continue")]
    continues: bool,
    #[serde(default)]
    routes: Vec<Self>,
}

/// A validated route, its inherited settings resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    path: String,
    /// What identifies the route in group keys: see [`Route::id`].
    id: String,
    matchers: Vec<Matcher>,
    receiver: String,
    group_by: Vec<String>,
    timing: Timing,
    continues: bool,
    routes: Vec<Self>,
}

impl Route {
    /// Where the route sits: its 1-based position among its siblings,
    /// prefixed by its parent's, such as `2` or `2.1`. It names the route in
    /// errors; it moves when the file's routes are reordered, so nothing
    /// stored is keyed by it.
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    /// What the route matches and where it sends, all the way down: the
    /// [`Matcher`]s of each ancestor and its own, sorted, from the root to
    /// the route and joined with `/`, then `>` and the receiver; a route
    /// under none with matchers reads `>receiver`. It stays the same when
    /// routes are inserted or reordered around this one, and changes when
    /// the route's matchers or receiver do, so it, not [`Route::path`],
    /// identifies a route's groups and their notification log.
    pub(crate) fn id(&self) -> &str {
        &self.id
    }

    /// The conditions; empty matches every alert.
    #[must_use]
    pub fn matchers(&self) -> &[Matcher] {
        &self.matchers
    }

    /// The receiver alerts handled here go to.
    #[must_use]
    pub fn receiver(&self) -> &str {
        &self.receiver
    }

    /// The labels alerts are grouped by.
    #[must_use]
    pub fn group_by(&self) -> &[String] {
        &self.group_by
    }

    /// When notifications go out.
    #[must_use]
    pub const fn timing(&self) -> Timing {
        self.timing
    }

    /// Whether the next sibling routes are tried after this one matches.
    #[must_use]
    pub const fn continues(&self) -> bool {
        self.continues
    }

    /// The child routes.
    #[must_use]
    pub fn routes(&self) -> &[Self] {
        &self.routes
    }

    fn matches(&self, labels: &Labels) -> bool {
        self.matchers.iter().all(|m| m.matches(labels))
    }
}

/// The settings a route passes down to its children.
struct Inherited<'a> {
    receiver: Option<&'a str>,
    group_by: Vec<String>,
    timing: Timing,
    /// The matchers of every ancestor so far, as [`Route::id`] joins them
    /// after its own.
    matchers: String,
}

/// The validated routes, under an implicit root that matches everything and
/// has no receiver.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RouteTree {
    routes: Vec<Route>,
}

impl RouteTree {
    /// Validates `defs` against the receiver `names` and resolves what each
    /// route inherits.
    ///
    /// # Errors
    ///
    /// The [`AlertingError`] of the first route that has no receiver, names
    /// one that does not exist, uses an invalid label name, or sets a timing
    /// under 1s or a `repeat` shorter than its `group_interval`.
    pub fn new(defs: Vec<RouteDef>, names: &BTreeSet<&str>) -> Result<Self, AlertingError> {
        let root = Inherited {
            receiver: None,
            group_by: DEFAULT_GROUP_BY.map(str::to_owned).to_vec(),
            timing: Timing::default(),
            matchers: String::new(),
        };
        Ok(Self { routes: build(defs, "", &root, names)? })
    }

    /// The top-level routes.
    #[must_use]
    pub fn routes(&self) -> &[Route] {
        &self.routes
    }

    /// The routes that handle an alert with `labels`, in tree order; empty
    /// when none matches.
    #[must_use]
    pub fn matches(&self, labels: &Labels) -> Vec<&Route> {
        let mut out = Vec::new();
        walk(&self.routes, labels, &mut out);
        out
    }

    /// The route whose [`Route::path`] is `path`, at any depth.
    pub(crate) fn by_path(&self, path: &str) -> Option<&Route> {
        find(&self.routes, path)
    }
}

/// [`RouteTree::by_path`] over `routes`.
fn find<'a>(routes: &'a [Route], path: &str) -> Option<&'a Route> {
    for route in routes {
        if route.path() == path {
            return Some(route);
        }
        if let Some(found) = find(&route.routes, path) {
            return Some(found);
        }
    }
    None
}

/// Adds the routes under `routes` that handle `labels` to `out`; whether
/// any of `routes` matched.
fn walk<'a>(routes: &'a [Route], labels: &Labels, out: &mut Vec<&'a Route>) -> bool {
    let mut matched = false;
    for route in routes {
        if !route.matches(labels) {
            continue;
        }
        matched = true;
        if !walk(&route.routes, labels, out) {
            out.push(route);
        }
        if !route.continues {
            break;
        }
    }
    matched
}

fn build(
    defs: Vec<RouteDef>,
    parent: &str,
    inherited: &Inherited<'_>,
    names: &BTreeSet<&str>,
) -> Result<Vec<Route>, AlertingError> {
    let mut routes = Vec::with_capacity(defs.len());
    for (n, def) in (1_u32..).zip(defs) {
        let path = if parent.is_empty() { n.to_string() } else { format!("{parent}.{n}") };
        routes.push(build_one(def, path, inherited, names)?);
    }
    Ok(routes)
}

fn build_one(
    def: RouteDef,
    path: String,
    inherited: &Inherited<'_>,
    names: &BTreeSet<&str>,
) -> Result<Route, AlertingError> {
    let receiver = match def.receiver.as_deref().or(inherited.receiver) {
        None => return Err(AlertingError::NoReceiver { route: path }),
        Some(name) if !names.contains(name) => {
            return Err(AlertingError::UnknownReceiver { route: path, receiver: name.to_owned() });
        }
        Some(name) => name.to_owned(),
    };
    let bad_name = |name: &str, in_group_by| AlertingError::InvalidLabelName {
        route: path.clone(),
        name: name.to_owned(),
        in_group_by,
    };
    let mut matchers = Vec::with_capacity(def.equal.len().saturating_add(def.matchers.len()));
    for (name, value) in def.equal {
        let matcher = Matcher::new(name, MatchOp::Equal, value);
        matchers.push(matcher.map_err(|LabelNameError(name)| bad_name(&name, false))?);
    }
    matchers.extend(def.matchers);
    let chain = chain(&inherited.matchers, &matchers);
    let id = format!("{chain}>{receiver}");
    let group_by = def.group_by.unwrap_or_else(|| inherited.group_by.clone());
    if let Some(name) = group_by.iter().find(|name| !is_label_name(name)) {
        return Err(bad_name(name, true));
    }
    let pick = |own: Option<Interval>, parent: Duration| own.map_or(parent, Interval::as_duration);
    let timing = Timing {
        group_wait: pick(def.group_wait, inherited.timing.group_wait),
        group_interval: pick(def.group_interval, inherited.timing.group_interval),
        repeat: pick(def.repeat, inherited.timing.repeat),
    };
    check_timing(&timing, &path)?;
    let child = Inherited {
        receiver: Some(&receiver),
        group_by: group_by.clone(),
        timing,
        matchers: chain,
    };
    let routes = build(def.routes, &path, &child, names)?;
    Ok(Route { path, id, matchers, receiver, group_by, timing, continues: def.continues, routes })
}

/// The matchers that identify a route: `ancestors`, the chain so far, then
/// `own` sorted and without repeats, joined with `/`; empty when there are
/// none. A route thus reads the same however its matchers are written or
/// ordered.
fn chain(ancestors: &str, own: &[Matcher]) -> String {
    let mut own: Vec<&Matcher> = own.iter().collect();
    own.sort();
    own.dedup();
    let mut chain = ancestors.to_owned();
    if own.is_empty() {
        return chain;
    }
    if !chain.is_empty() {
        chain.push('/');
    }
    for (n, matcher) in own.iter().enumerate() {
        if n > 0 {
            chain.push(',');
        }
        // Writing to a String cannot fail.
        let _ = write!(chain, "{matcher}");
    }
    chain
}

fn check_timing(timing: &Timing, route: &str) -> Result<(), AlertingError> {
    for (setting, value) in [
        ("group_wait", timing.group_wait),
        ("group_interval", timing.group_interval),
        ("repeat", timing.repeat),
    ] {
        if value < MIN_TIMING {
            return Err(AlertingError::TimingTooShort { route: route.to_owned(), setting, value });
        }
    }
    if timing.repeat < timing.group_interval {
        return Err(AlertingError::RepeatBelowInterval {
            route: route.to_owned(),
            repeat: timing.repeat,
            group_interval: timing.group_interval,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::test_support::labels;

    #[derive(Debug, Deserialize)]
    struct File {
        route: Vec<RouteDef>,
    }

    const RECEIVERS: [&str; 4] = ["default", "db", "pager", "team-core"];

    fn tree(toml: &str) -> Result<RouteTree, String> {
        let file: File = toml::from_str(toml).map_err(|e| e.to_string())?;
        RouteTree::new(file.route, &RECEIVERS.into_iter().collect()).map_err(|e| e.to_string())
    }

    /// A tree exercising nesting, `continue`, `!=` and a default route.
    const TREE: &str = r#"
[[route]]
match = { env = "prod" }
receiver = "pager"
continue = true

[[route]]
match = { team = "core" }
receiver = "team-core"

  [[route.routes]]
  matchers = ["kind = tcp", "env != prod"]
  receiver = "db"

[[route]]
receiver = "default"
"#;

    #[test]
    fn route_matching_table() {
        let tree = tree(TREE).unwrap();
        type Case<'a> = (&'a [(&'a str, &'a str)], &'a [&'a str]);
        let cases: [Case<'_>; 7] = [
            // prod continues into the next routes; core handles it itself
            // because its child excludes prod.
            (&[("env", "prod"), ("team", "core"), ("kind", "tcp")], &["1", "2"]),
            // prod, not core: continues past 1 and 2 to the default.
            (&[("env", "prod"), ("team", "web")], &["1", "3"]),
            // core over tcp outside prod: the child wins over its parent.
            (&[("env", "dev"), ("team", "core"), ("kind", "tcp")], &["2.1"]),
            // a missing env is "", which is not "prod".
            (&[("team", "core"), ("kind", "tcp")], &["2.1"]),
            (&[("team", "core"), ("kind", "http")], &["2"]),
            // first match wins: core stops before the default.
            (&[("team", "core")], &["2"]),
            // nothing else matches: the default route.
            (&[], &["3"]),
        ];
        for (alert, expected) in cases {
            let got: Vec<&str> = tree.matches(&labels(alert)).iter().map(|r| r.path()).collect();
            assert_eq!(got, expected, "{alert:?}");
        }
    }

    #[test]
    fn without_a_default_route_an_alert_may_match_nothing() {
        let tree = tree(
            "[[route]]
match = { env = \"prod\" }
receiver = \"pager\"",
        )
        .unwrap();
        assert_eq!(tree.matches(&labels(&[("env", "dev")])), Vec::<&Route>::new());
        assert_eq!(RouteTree::default().matches(&labels(&[])), Vec::<&Route>::new());
    }

    #[test]
    fn a_route_is_identified_by_what_it_matches_and_where_it_sends() {
        fn ids(routes: &[Route], out: &mut Vec<String>) {
            for route in routes {
                out.push(route.id().to_owned());
                ids(&route.routes, out);
            }
        }
        let ids = |tree: &RouteTree| {
            let mut out = Vec::new();
            ids(&tree.routes, &mut out);
            out
        };
        // In tree order: 1, 2, 2.1, 3. A child's own matchers come sorted
        // after its parent's.
        assert_eq!(
            ids(&tree(TREE).unwrap()),
            [
                "env=\"prod\">pager",
                "team=\"core\">team-core",
                "team=\"core\"/env!=\"prod\",kind=\"tcp\">db",
                ">default",
            ]
        );
        // The same routes below one inserted above them, and with the two
        // top ones swapped, keep their identities.
        let above = TREE.replace("[[route]]\nmatch = { env = \"prod\" }", "[[route]]\nmatch = { env = \"staging\" }\nreceiver = \"default\"\ncontinue = true\n\n[[route]]\nmatch = { env = \"prod\" }");
        assert_eq!(
            ids(&tree(&above).unwrap())[1..],
            [
                "env=\"prod\">pager",
                "team=\"core\">team-core",
                "team=\"core\"/env!=\"prod\",kind=\"tcp\">db",
                ">default",
            ]
        );
        // However its matchers are written or ordered.
        let table =
            tree("[[route]]\nmatch = { a = \"1\", b = \"2\" }\nreceiver = \"pager\"").unwrap();
        let list = tree(
            "[[route]]\nmatchers = [\"b = \\\"2\\\"\", \"a = \\\"1\\\"\"]\nreceiver = \"pager\"",
        )
        .unwrap();
        assert_eq!(table.routes()[0].id(), list.routes()[0].id());
        // But not when it matches or sends differently.
        let elsewhere =
            tree("[[route]]\nmatch = { a = \"1\", b = \"2\" }\nreceiver = \"db\"").unwrap();
        assert_ne!(table.routes()[0].id(), elsewhere.routes()[0].id());
        assert_eq!(
            tree(TREE).unwrap().by_path("2.1").unwrap().id(),
            "team=\"core\"/env!=\"prod\",kind=\"tcp\">db"
        );
        assert_eq!(tree(TREE).unwrap().by_path("2.2"), None);
    }

    #[test]
    fn children_inherit_receiver_grouping_and_timing() {
        let tree = tree(
            r#"
[[route]]
receiver = "pager"
group_by = ["env"]
group_wait = "10s"
repeat = "1h"
  [[route.routes]]
  match = { team = "core" }
  group_interval = "1m"
"#,
        )
        .unwrap();
        let root = &tree.routes()[0];
        let child = &root.routes()[0];
        assert_eq!(child.receiver(), "pager");
        assert_eq!(child.group_by(), ["env"]);
        let timing = child.timing();
        assert_eq!(timing.group_wait, Duration::from_secs(10));
        assert_eq!(timing.group_interval, Duration::from_secs(60));
        assert_eq!(timing.repeat, Duration::from_secs(3600));
        assert_eq!(root.timing().group_interval, DEFAULT_GROUP_INTERVAL);
    }

    #[test]
    fn defaults_follow_alertmanager() {
        let tree = tree(
            "[[route]]
receiver = \"pager\"",
        )
        .unwrap();
        let route = &tree.routes()[0];
        assert_eq!(route.group_by(), ["alertname", "monitor"]);
        assert_eq!(route.timing(), Timing::default());
        assert!(!route.continues());
        assert_eq!(route.matchers(), <&[Matcher]>::default());
    }

    #[test]
    fn matchers_parse() {
        let m: Matcher = "env=prod".parse().unwrap();
        assert_eq!(m, Matcher::new("env", MatchOp::Equal, "prod").unwrap());
        let m: Matcher = r#" team != "core team" "#.parse().unwrap();
        assert_eq!(m, Matcher::new("team", MatchOp::NotEqual, "core team").unwrap());
        assert_eq!(m.to_string(), r#"team!="core team""#);
        let m: Matcher = "env = \"\"".parse().unwrap();
        assert!(m.matches(&labels(&[])));
        assert!(!m.matches(&labels(&[("env", "x")])));
        for (bad, needle) in [
            ("env=~prod", "regular expressions"),
            ("env", "expected"),
            ("= prod", "not a valid label name"),
            ("1env = x", "not a valid label name"),
            ("my-env = x", "not a valid label name"),
        ] {
            let err = bad.parse::<Matcher>().unwrap_err().to_string();
            assert!(err.contains(needle), "{bad}: {err}");
        }
        let input = |s: &str| s.to_owned();
        assert_eq!("env=~prod".parse::<Matcher>(), Err(MatcherError::Regex(input("env=~prod"))));
        assert_eq!("env !~ x".parse::<Matcher>(), Err(MatcherError::Regex(input("env !~ x"))));
        assert_eq!("env".parse::<Matcher>(), Err(MatcherError::MissingOperator(input("env"))));
        assert_eq!(
            "env ! x".parse::<Matcher>(),
            Err(MatcherError::MissingOperator(input("env ! x")))
        );
        assert_eq!(
            "my-env = x".parse::<Matcher>(),
            Err(MatcherError::LabelName {
                input: input("my-env = x"),
                error: LabelNameError("my-env".to_owned()),
            })
        );
        assert_eq!(
            Matcher::new("my-env", MatchOp::Equal, "x").unwrap_err().to_string(),
            "`my-env` is not a valid label name"
        );
    }

    #[test]
    fn a_quoted_value_may_hold_operators_quotes_and_backslashes() {
        for (text, op, value) in [
            (r#"q = "a!=b""#, MatchOp::Equal, "a!=b"),
            (r#"q != "a=~b!~c""#, MatchOp::NotEqual, "a=~b!~c"),
            (r#"q = "say \"hi\"""#, MatchOp::Equal, r#"say "hi""#),
            (r#"p = "C:\\x""#, MatchOp::Equal, r"C:\x"),
            // A backslash before anything else is kept, as typed.
            (r#"p = "C:\x""#, MatchOp::Equal, r"C:\x"),
            // What an older build stored with `{:?}`.
            (r#"m = "line\nnext\u{301}""#, MatchOp::Equal, "line\nnext\u{301}"),
            ("q = a!=b", MatchOp::Equal, "a!=b"),
        ] {
            let m: Matcher = text.parse().unwrap();
            assert_eq!((m.op(), m.value()), (op, value), "{text}");
        }
        let m = Matcher::new("team", MatchOp::Equal, "a\"b\\c\u{7}").unwrap();
        assert_eq!(m.to_string(), r#"team="a\"b\\c\u{7}""#);
    }

    fn any_matcher() -> impl Strategy<Value = Matcher> {
        let name = "[A-Za-z_][A-Za-z0-9_]{0,8}";
        let op = prop_oneof![Just(MatchOp::Equal), Just(MatchOp::NotEqual)];
        let value = prop::collection::vec(any::<char>(), 0..24).prop_map(String::from_iter);
        (name, op, value).prop_map(|(name, op, value)| Matcher::new(name, op, value).unwrap())
    }

    proptest! {
        #[test]
        fn display_and_parse_round_trip(matcher in any_matcher()) {
            prop_assert_eq!(matcher.to_string().parse::<Matcher>(), Ok(matcher));
        }
    }

    #[test]
    fn invalid_routes_get_a_pointed_error() {
        for (toml, needle) in [
            ("[[route]]\nmatch = { env = \"prod\" }", "route 1: no receiver"),
            ("[[route]]\nreceiver = \"nobody\"", "route 1: receiver `nobody` does not exist"),
            (
                "[[route]]\nreceiver = \"pager\"\n[[route.routes]]\nreceiver = \"x\"",
                "route 1.1: receiver `x` does not exist",
            ),
            ("[[route]]\nreceiver = \"pager\"\nrepeat = \"1m\"", "route 1: repeat 60s is shorter"),
            (
                "[[route]]\nreceiver = \"pager\"\ngroup_wait = \"500ms\"",
                "group_wait 500ms is below",
            ),
            ("[[route]]\nreceiver = \"pager\"\ngroup_by = [\"a b\"]", "group_by: `a b` is not"),
            ("[[route]]\nreceiver = \"pager\"\nmatch = { \"a-b\" = \"x\" }", "`a-b` is not"),
            ("[[route]]\nreceiver = \"pager\"\nrepeat = \"0s\"", "greater than zero"),
            ("[[route]]\nreceiver = \"pager\"\nmatchers = [\"a=~b\"]", "regular expressions"),
            (
                "[[route]]\nreceiver = \"pager\"\nrepeat_interval = \"1h\"",
                "unknown field `repeat_interval`",
            ),
        ] {
            let err = tree(toml).unwrap_err();
            assert!(err.contains(needle), "{toml}: {err}");
        }
    }
}
