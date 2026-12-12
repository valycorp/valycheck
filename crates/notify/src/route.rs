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
use std::time::Duration;

use serde::Deserialize;
use valycheck_core::{Interval, Labels, is_label_name};

use crate::matcher::{LabelNameError, MatchOp, Matcher};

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
