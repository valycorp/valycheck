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
use std::fmt;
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

/// How a [`Matcher`] compares a label with its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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
#[derive(Debug, Clone, PartialEq, Eq, Hash, Deserialize)]
#[serde(try_from = "String")]
pub struct Matcher {
    /// The label name.
    pub name: String,
    /// The comparison.
    pub op: MatchOp,
    /// The value compared with.
    pub value: String,
}

impl Matcher {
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
        write!(f, "{}{op}{:?}", self.name, self.value)
    }
}

impl FromStr for Matcher {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let invalid = |why: &str| format!("invalid matcher `{s}`: {why}");
        if s.contains("=~") || s.contains("!~") {
            return Err(invalid("regular expressions (=~, !~) are not supported"));
        }
        let (name, op, value) = if let Some((name, value)) = s.split_once("!=") {
            (name, MatchOp::NotEqual, value)
        } else if let Some((name, value)) = s.split_once('=') {
            (name, MatchOp::Equal, value)
        } else {
            return Err(invalid("expected `name = value` or `name != value`"));
        };
        let name = name.trim();
        check_label_name(name).map_err(|why| invalid(&why))?;
        let value = value.trim();
        let value = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(value);
        Ok(Self { name: name.to_owned(), op, value: value.to_owned() })
    }
}

impl TryFrom<String> for Matcher {
    type Error = String;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        s.parse()
    }
}

/// A label name: ASCII letters, digits and `_`, not starting with a digit,
/// as in Prometheus.
fn check_label_name(name: &str) -> Result<(), String> {
    let mut chars = name.chars();
    let valid_start = chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
    if valid_start && chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        Ok(())
    } else {
        Err(format!("`{name}` is not a valid label name"))
    }
}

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
    matchers: Vec<Matcher>,
    receiver: String,
    group_by: Vec<String>,
    timing: Timing,
    continues: bool,
    routes: Vec<Self>,
}

impl Route {
    /// Where the route sits: its 1-based position among its siblings,
    /// prefixed by its parent's, such as `2` or `2.1`. Stable while the
    /// file's routes are.
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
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
    /// A message naming the route (by [`Route::path`]) that has no receiver,
    /// names one that does not exist, uses an invalid label name, or sets a
    /// timing under 1s or a `repeat` shorter than its `group_interval`.
    pub fn new(defs: Vec<RouteDef>, names: &BTreeSet<&str>) -> Result<Self, String> {
        let root = Inherited {
            receiver: None,
            group_by: DEFAULT_GROUP_BY.map(str::to_owned).to_vec(),
            timing: Timing::default(),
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
) -> Result<Vec<Route>, String> {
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
) -> Result<Route, String> {
    let fail = |why: String| format!("route {path}: {why}");
    let receiver = match def.receiver.as_deref().or(inherited.receiver) {
        None => return Err(fail("no receiver (set `receiver` here or on a parent route)".into())),
        Some(name) if !names.contains(name) => {
            return Err(fail(format!("receiver `{name}` does not exist")));
        }
        Some(name) => name.to_owned(),
    };
    let mut matchers = Vec::with_capacity(def.equal.len().saturating_add(def.matchers.len()));
    for (name, value) in def.equal {
        check_label_name(&name).map_err(fail)?;
        matchers.push(Matcher { name, op: MatchOp::Equal, value });
    }
    matchers.extend(def.matchers);
    let group_by = def.group_by.unwrap_or_else(|| inherited.group_by.clone());
    for name in &group_by {
        check_label_name(name).map_err(|why| fail(format!("group_by: {why}")))?;
    }
    let pick = |own: Option<Interval>, parent: Duration| own.map_or(parent, Interval::as_duration);
    let timing = Timing {
        group_wait: pick(def.group_wait, inherited.timing.group_wait),
        group_interval: pick(def.group_interval, inherited.timing.group_interval),
        repeat: pick(def.repeat, inherited.timing.repeat),
    };
    check_timing(&timing).map_err(fail)?;
    let child = Inherited { receiver: Some(&receiver), group_by: group_by.clone(), timing };
    let routes = build(def.routes, &path, &child, names)?;
    Ok(Route { path, matchers, receiver, group_by, timing, continues: def.continues, routes })
}

fn check_timing(timing: &Timing) -> Result<(), String> {
    for (name, value) in [
        ("group_wait", timing.group_wait),
        ("group_interval", timing.group_interval),
        ("repeat", timing.repeat),
    ] {
        if value < MIN_TIMING {
            return Err(format!("{name} {value:?} is below the minimum of 1s"));
        }
    }
    if timing.repeat < timing.group_interval {
        return Err(format!(
            "repeat {:?} is shorter than group_interval {:?}",
            timing.repeat, timing.group_interval
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Deserialize)]
    struct File {
        route: Vec<RouteDef>,
    }

    const RECEIVERS: [&str; 4] = ["default", "db", "pager", "team-core"];

    fn tree(toml: &str) -> Result<RouteTree, String> {
        let file: File = toml::from_str(toml).map_err(|e| e.to_string())?;
        RouteTree::new(file.route, &RECEIVERS.into_iter().collect())
    }

    fn labels(pairs: &[(&str, &str)]) -> Labels {
        pairs.iter().map(|&(k, v)| (k.to_owned(), v.to_owned())).collect()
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
        assert_eq!(m, Matcher { name: "env".into(), op: MatchOp::Equal, value: "prod".into() });
        let m: Matcher = r#" team != "core team" "#.parse().unwrap();
        assert_eq!(
            m,
            Matcher { name: "team".into(), op: MatchOp::NotEqual, value: "core team".into() }
        );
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
            let err = bad.parse::<Matcher>().unwrap_err();
            assert!(err.contains(needle), "{bad}: {err}");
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
