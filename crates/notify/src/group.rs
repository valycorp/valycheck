//! Alert groups: which alerts are notified together, and when.
//!
//! This is the clock-free half of the dispatcher, following Alertmanager's
//! aggregation groups. Every route that handles an alert puts it into the
//! group named by the route and the alert's values of the route's
//! `group_by` labels. A new group is first flushed `group_wait` after it
//! starts, and then every `group_interval`. At each flush [`needs_update`]
//! compares the group with the last notification its receiver got and says
//! whether to send: when an alert started firing or resolved since, or when
//! nothing changed but `repeat` has passed. After a successful flush the
//! resolved alerts leave the group, and a group with no alert left is gone.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::time::Duration;

use jiff::Timestamp;
use valycheck_core::Labels;

use crate::matcher::write_quoted;
use crate::{Alert, AlertState, Annotations, Fingerprint, Route, RouteTree};

/// The group key of a test notification ([`Notification::test`]).
///
/// It is sent and logged under it. A real group key ends in `:{...}`, so
/// it never reads `test`, and a log row with nothing firing never counts as
/// a group's last send.
pub const TEST_GROUP_KEY: &str = "test";

/// The `alertname` of a test notification's one alert.
pub const TEST_ALERTNAME: &str = "TestNotification";

/// Which group an alert is in: its route and the alert's values of the
/// route's `group_by` labels.
///
/// The route's part is what it matches (its matchers and each ancestor's,
/// joined with `/`) then `>` and its receiver, so the key reads
/// `team="core">pager:{alertname="MonitorDown"}`, or `>pager:{...}` for a
/// route with no matchers above it. It stays the same across restarts and
/// reloads and when routes are inserted or reordered, since it depends on
/// no route's position. Values are quoted by the crate's own escaping
/// (`matcher::write_quoted`), never by `{:?}`, whose output follows the
/// toolchain's Unicode tables.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GroupKey(String);

impl GroupKey {
    /// The key of `labels`' group under `route`, and the group labels.
    fn of(route: &Route, labels: &Labels) -> (Self, Labels) {
        let grouped: Labels = route
            .group_by()
            .iter()
            .filter_map(|name| labels.get(name).map(|value| (name.clone(), value.clone())))
            .collect();
        let mut key = format!("{}:{{", route.id());
        for (n, (name, value)) in grouped.iter().enumerate() {
            if n > 0 {
                key.push(',');
            }
            key.push_str(name);
            key.push('=');
            // Writing to a String cannot fail.
            let _ = write_quoted(&mut key, value);
        }
        key.push('}');
        (Self(key), grouped)
    }

    /// A key read back from storage.
    pub(crate) const fn from_stored(key: String) -> Self {
        Self(key)
    }

    /// The key as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for GroupKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What a receiver is sent: the alerts of one group, firing and resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    /// The receiver's name.
    pub receiver: String,
    /// The group.
    pub group_key: GroupKey,
    /// The labels the group is grouped by, with the group's values.
    pub group_labels: Labels,
    /// The group's alerts, oldest first.
    pub alerts: Vec<Alert>,
}

impl Notification {
    /// A test notification for `receiver`, as the receivers page's "send
    /// test" button sends it: one firing alert named [`TEST_ALERTNAME`],
    /// started `at`, alone in the group [`TEST_GROUP_KEY`]. It belongs to
    /// no monitor, so it is never stored as an alert.
    #[must_use]
    pub fn test(receiver: impl Into<String>, at: Timestamp) -> Self {
        let labels = Labels::from([("alertname".to_owned(), TEST_ALERTNAME.to_owned())]);
        let summary = "A test notification from valycheck: this receiver works.".to_owned();
        let annotations = Annotations::from([("summary".to_owned(), summary)]);
        Self {
            receiver: receiver.into(),
            group_key: GroupKey(TEST_GROUP_KEY.to_owned()),
            group_labels: labels.clone(),
            alerts: vec![Alert::restore(labels, annotations, at, None)],
        }
    }

    /// Firing while any alert fires, resolved once all have.
    #[must_use]
    pub fn status(&self) -> AlertState {
        if self.alerts.iter().any(|a| a.state() == AlertState::Firing) {
            AlertState::Firing
        } else {
            AlertState::Resolved
        }
    }
}

/// One notification attempt, as the notification log keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendLog {
    /// The receiver's name.
    pub receiver: String,
    /// The group.
    pub group_key: GroupKey,
    /// When it was attempted.
    pub at: Timestamp,
    /// The alerts it reported firing.
    pub firing: BTreeSet<Fingerprint>,
    /// The alerts it reported resolved.
    pub resolved: BTreeSet<Fingerprint>,
    /// Why it failed; `None` when it was sent.
    pub error: Option<String>,
}

/// Whether a group whose alerts are `firing` and `resolved` now should be
/// notified, given the receiver's `last` successful notification about it.
///
/// Alertmanager's rule: a group never notified is notified once something
/// fires; one with a new firing alert is notified; one with nothing firing
/// is notified only when the last notification still said firing (alerts
/// that fired and resolved in between are news to nobody); one with a newly
/// resolved alert is notified; otherwise only once `repeat` has passed since
/// the last notification.
#[must_use]
pub fn needs_update(
    last: Option<&SendLog>,
    firing: &BTreeSet<Fingerprint>,
    resolved: &BTreeSet<Fingerprint>,
    repeat: Duration,
    now: Timestamp,
) -> bool {
    let Some(last) = last else {
        return !firing.is_empty();
    };
    if !firing.is_subset(&last.firing) {
        return true;
    }
    if firing.is_empty() {
        return !last.firing.is_empty();
    }
    if !resolved.is_subset(&last.resolved) {
        return true;
    }
    later(last.at, repeat) <= now
}

/// The receiver and key of every group `routes` put `alert` in.
pub(crate) fn group_keys(routes: &RouteTree, alert: &Alert) -> Vec<(String, GroupKey)> {
    let labels = alert.labels();
    routes
        .matches(labels)
        .into_iter()
        .map(|route| (route.receiver().to_owned(), GroupKey::of(route, labels).0))
        .collect()
}

/// `at` plus `by`, or the end of time when that overflows.
pub(crate) fn later(at: Timestamp, by: Duration) -> Timestamp {
    at.checked_add(by).unwrap_or(Timestamp::MAX)
}

/// One group's state.
#[derive(Debug, Clone)]
struct Group {
    receiver: String,
    labels: Labels,
    /// Its route's `group_interval`.
    interval: Duration,
    repeat: Duration,
    alerts: BTreeMap<Fingerprint, Alert>,
    /// When it is flushed next.
    next: Timestamp,
    /// Whether it was flushed at least once.
    flushed: bool,
}

/// A group ready to flush: the notification it would send and what that
/// is compared with the log by.
#[derive(Debug, Clone)]
pub(crate) struct Batch {
    pub notification: Notification,
    pub firing: BTreeSet<Fingerprint>,
    pub resolved: BTreeSet<Fingerprint>,
    pub repeat: Duration,
}

/// Every alert group.
#[derive(Debug, Clone, Default)]
pub(crate) struct Groups {
    groups: BTreeMap<GroupKey, Group>,
}

impl Groups {
    /// Adds `alert`, or its new state, to the group of every route that
    /// handles it; an alert no route handles goes nowhere.
    ///
    /// A new group waits `group_wait` from the alert's start, so an alert
    /// older than that (one restored after a restart) flushes at once.
    pub fn insert(&mut self, routes: &RouteTree, alert: &Alert, now: Timestamp) {
        for route in routes.matches(alert.labels()) {
            let (key, labels) = GroupKey::of(route, alert.labels());
            let timing = route.timing();
            let ripe = later(alert.started_at(), timing.group_wait).max(now);
            let group = self.groups.entry(key).or_insert_with(|| Group {
                receiver: route.receiver().to_owned(),
                labels,
                interval: timing.group_interval,
                repeat: timing.repeat,
                alerts: BTreeMap::new(),
                next: ripe.min(later(now, timing.group_wait)),
                flushed: false,
            });
            if !group.flushed {
                group.next = group.next.min(ripe);
            }
            group.alerts.insert(alert.fingerprint(), alert.clone());
        }
    }

    /// Whether the group `key` exists.
    pub fn contains(&self, key: &GroupKey) -> bool {
        self.groups.contains_key(key)
    }

    /// Every alert in a group, once each.
    pub fn alerts(&self) -> BTreeMap<Fingerprint, Alert> {
        let all = self.groups.values().flat_map(|g| g.alerts.iter());
        all.map(|(fp, alert)| (*fp, alert.clone())).collect()
    }

    /// When the next group due is due among those of the receivers that are
    /// not `busy` with a send, if any is.
    pub fn next_due(&self, busy: &BTreeSet<String>) -> Option<Timestamp> {
        self.groups.values().filter(|g| !busy.contains(&g.receiver)).map(|g| g.next).min()
    }

    /// The groups due at `now`.
    pub fn due(&self, now: Timestamp) -> Vec<GroupKey> {
        self.groups.iter().filter(|(_, g)| g.next <= now).map(|(key, _)| key.clone()).collect()
    }

    /// What flushing the group `key` would send.
    pub fn batch(&self, key: &GroupKey) -> Option<Batch> {
        let group = self.groups.get(key)?;
        let (mut firing, mut resolved) = (BTreeSet::new(), BTreeSet::new());
        for (fp, alert) in &group.alerts {
            match alert.state() {
                AlertState::Firing => firing.insert(*fp),
                AlertState::Resolved => resolved.insert(*fp),
            };
        }
        let mut alerts: Vec<Alert> = group.alerts.values().cloned().collect();
        alerts.sort_by_key(|a| (a.started_at(), a.fingerprint()));
        Some(Batch {
            notification: Notification {
                receiver: group.receiver.clone(),
                group_key: key.clone(),
                group_labels: group.labels.clone(),
                alerts,
            },
            firing,
            resolved,
            repeat: group.repeat,
        })
    }

    /// Records that the group `key` was flushed at `now`: `done` when its
    /// receiver has what it needs (sent, or nothing to send), and then the
    /// resolved alerts among `told` leave it. Not done, the same alerts go
    /// again next time. The next flush is `group_interval` away; a group
    /// left empty is gone.
    pub fn flushed(
        &mut self,
        key: &GroupKey,
        done: bool,
        now: Timestamp,
        told: &BTreeSet<Fingerprint>,
    ) {
        let Some(group) = self.groups.get_mut(key) else {
            return;
        };
        if done {
            group
                .alerts
                .retain(|fp, alert| alert.state() == AlertState::Firing || !told.contains(fp));
            if group.alerts.is_empty() {
                self.groups.remove(key);
                return;
            }
        }
        group.flushed = true;
        group.next = later(now, group.interval);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet as Set;

    use serde::Deserialize;
    use valycheck_core::Monitor;

    use super::*;
    use crate::{RouteDef, test_support::at};

    fn fps(n: &[u64]) -> Set<Fingerprint> {
        n.iter().copied().map(Fingerprint::from_stored).collect()
    }

    fn log(firing: &[u64], resolved: &[u64], secs: i64) -> SendLog {
        SendLog {
            receiver: "r".into(),
            group_key: GroupKey::from_stored("1:{}".into()),
            at: at(secs),
            firing: fps(firing),
            resolved: fps(resolved),
            error: None,
        }
    }

    #[test]
    fn a_test_notification_fires_one_alert_in_the_test_group() {
        let test = Notification::test("hook", at(0));
        assert_eq!((test.receiver.as_str(), test.group_key.as_str()), ("hook", TEST_GROUP_KEY));
        assert_eq!(test.status(), AlertState::Firing);
        let [alert] = test.alerts.as_slice() else { panic!("{test:?}") };
        assert_eq!(alert.labels().get("alertname").map(String::as_str), Some(TEST_ALERTNAME));
        assert!(alert.annotations().contains_key("summary"), "{alert:?}");
        assert_eq!(alert.started_at(), at(0));
    }

    #[test]
    fn needs_update_follows_alertmanager() {
        let hour = Duration::from_hours(1);
        let now = at(600);
        let cases = [
            // Never notified: only when something fires.
            (None, &[1][..], &[][..], true),
            (None, &[], &[1], false),
            // A new firing alert.
            (Some(log(&[1], &[], 0)), &[1, 2], &[], true),
            // Nothing changed, repeat not yet due.
            (Some(log(&[1], &[], 0)), &[1], &[], false),
            // All resolved, and the receiver was told firing.
            (Some(log(&[1], &[], 0)), &[], &[1], true),
            // Fired and resolved in between: nobody was told.
            (Some(log(&[], &[1], 0)), &[], &[2], false),
            // One of several resolved.
            (Some(log(&[1, 2], &[], 0)), &[1], &[2], true),
            // Already told about that resolution.
            (Some(log(&[1], &[2], 0)), &[1], &[2], false),
        ];
        for (last, firing, resolved, expected) in cases {
            let got = needs_update(last.as_ref(), &fps(firing), &fps(resolved), hour, now);
            assert_eq!(got, expected, "{last:?} {firing:?} {resolved:?}");
        }
        let old = log(&[1], &[], -3000);
        assert!(needs_update(Some(&old), &fps(&[1]), &fps(&[]), hour, now));
    }

    fn routes(toml: &str) -> RouteTree {
        #[derive(Deserialize)]
        struct File {
            route: Vec<RouteDef>,
        }
        let file: File = toml::from_str(toml).unwrap();
        RouteTree::new(file.route, &["a", "b"].into_iter().collect()).unwrap()
    }

    fn monitor(name: &str, team: &str) -> Monitor {
        let toml = format!(
            "name = \"{name}\"\ninterval = \"30s\"\nlabels = {{ team = \"{team}\" }}\n\
             check = {{ tcp = {{ host = \"h\", port = 1 }} }}"
        );
        toml::from_str(&toml).unwrap()
    }

    #[test]
    fn group_keys_name_the_route_and_the_grouped_values() {
        let tree = routes(
            "[[route]]\nreceiver = \"a\"\ngroup_by = [\"team\", \"missing\"]\ncontinue = true\n\
             [[route]]\nreceiver = \"b\"",
        );
        let mut groups = Groups::default();
        groups.insert(&tree, &Alert::firing(&monitor("api", "core"), at(0)), at(0));
        let keys: Vec<String> = groups.groups.keys().map(ToString::to_string).collect();
        assert_eq!(keys, [r#">a:{team="core"}"#, r#">b:{alertname="MonitorDown",monitor="api"}"#,]);
        let batch = groups.batch(&groups.due(at(30))[0]).unwrap();
        assert_eq!(batch.notification.receiver, "a");
        assert_eq!(batch.notification.group_labels, Labels::from([("team".into(), "core".into())]));
    }

    #[test]
    fn group_keys_escape_values_the_crates_own_way() {
        let tree = routes("[[route]]\nreceiver = \"a\"\ngroup_by = [\"team\"]");
        let route = &tree.routes()[0];
        for (value, key) in [
            ("core", r#">a:{team="core"}"#),
            (r#"a"b"#, r#">a:{team="a\"b"}"#),
            (r"c\d", r#">a:{team="c\\d"}"#),
            ("caf\u{e9}", ">a:{team=\"caf\u{e9}\"}"),
            // A combining accent, which `{:?}` escapes or not by toolchain.
            ("e\u{301}", ">a:{team=\"e\u{301}\"}"),
            ("tab\there", r#">a:{team="tab\there"}"#),
        ] {
            let labels = Labels::from([("team".to_owned(), value.to_owned())]);
            assert_eq!(GroupKey::of(route, &labels).0.as_str(), key, "{value:?}");
        }
    }

    #[test]
    fn a_group_waits_from_the_alerts_start_and_then_each_interval() {
        let tree = routes(
            "[[route]]\nreceiver = \"a\"\ngroup_by = [\"team\"]\n\
             group_wait = \"30s\"\ngroup_interval = \"5m\"",
        );
        let mut groups = Groups::default();
        groups.insert(&tree, &Alert::firing(&monitor("api", "core"), at(0)), at(0));
        assert_eq!(groups.next_due(&Set::new()), Some(at(30)));
        // An alert that started long ago (restored) makes the group due now.
        groups.insert(&tree, &Alert::firing(&monitor("db", "core"), at(-600)), at(10));
        assert_eq!(groups.next_due(&Set::new()), Some(at(10)));
        let key = groups.due(at(10)).remove(0);
        groups.flushed(&key, true, at(10), &Set::new());
        assert_eq!(groups.next_due(&Set::new()), Some(at(310)));
        // Once flushed, a new alert waits for the interval.
        groups.insert(&tree, &Alert::firing(&monitor("web", "core"), at(-600)), at(20));
        assert_eq!(groups.next_due(&Set::new()), Some(at(310)));
    }

    #[test]
    fn resolved_alerts_leave_after_a_successful_flush_only() {
        let tree = routes("[[route]]\nreceiver = \"a\"\ngroup_by = [\"team\"]");
        let mut groups = Groups::default();
        let api = Alert::firing(&monitor("api", "core"), at(0));
        let mut db = Alert::firing(&monitor("db", "core"), at(0));
        groups.insert(&tree, &api, at(0));
        groups.insert(&tree, &db, at(0));
        db.resolve(at(5));
        groups.insert(&tree, &db, at(5));
        let key = groups.due(at(30)).remove(0);
        let batch = groups.batch(&key).unwrap();
        assert_eq!((batch.firing.len(), batch.resolved.len()), (1, 1));
        groups.flushed(&key, false, at(30), &Set::new());
        assert_eq!(groups.batch(&key).unwrap().resolved.len(), 1);
        groups.flushed(&key, true, at(330), &batch.resolved);
        assert_eq!(groups.batch(&key).unwrap().notification.alerts, std::slice::from_ref(&api));
        let mut web = Alert::firing(&monitor("web", "core"), at(0));
        groups.insert(&tree, &web, at(350));
        let mut api = api;
        api.resolve(at(400));
        groups.insert(&tree, &api, at(400));
        let batch = groups.batch(&key).unwrap();
        // Resolved after that batch was taken, as while its send ran: the
        // receiver is not told about it, so it stays for the next flush.
        web.resolve(at(450));
        groups.insert(&tree, &web, at(450));
        groups.flushed(&key, true, at(630), &batch.resolved);
        assert_eq!(groups.batch(&key).unwrap().notification.alerts, std::slice::from_ref(&web));
        let batch = groups.batch(&key).unwrap();
        groups.flushed(&key, true, at(930), &batch.resolved);
        assert_eq!(groups.next_due(&Set::new()), None);
    }
}
