//! Alerts: what a monitor going down looks like to the alerting side.

use std::collections::BTreeMap;
use std::fmt;

use jiff::Timestamp;
use valycheck_core::{Check, Health, Labels, Monitor, Transition};

/// The `alertname` of a monitor that is down.
pub const ALERTNAME_DOWN: &str = "MonitorDown";

/// Free-form text about an alert, such as its `summary`; not part of its
/// identity.
pub type Annotations = BTreeMap<String, String>;

/// Whether an alert is still going on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AlertState {
    /// The monitor is down.
    Firing,
    /// The monitor came back.
    Resolved,
}

/// What a transition does to a monitor's alert.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Change {
    /// The monitor went down: an alert starts.
    Fire,
    /// The monitor left down: its alert ends.
    Resolve,
}

impl Change {
    /// The change `transition` makes, if any.
    ///
    /// Only down matters: a transition to [`Health::Down`] fires and one
    /// from it resolves. Up to pending and pending back to up change nothing,
    /// so a monitor that recovers while retrying notifies nobody.
    #[must_use]
    pub const fn of(transition: &Transition) -> Option<Self> {
        match (transition.from, transition.to) {
            (Health::Down, Health::Down) => None,
            (_, Health::Down) => Some(Self::Fire),
            (Health::Down, _) => Some(Self::Resolve),
            _ => None,
        }
    }
}

/// An alert's identity: a hash of its labels, stable across restarts and
/// releases.
///
/// It is Prometheus' and Alertmanager's label-set fingerprint: 64-bit
/// FNV-1a over each label in name order, as the name, a `0xff` byte, the
/// value and another `0xff`. FNV-1a is fixed by its spec (no random keys,
/// unlike std's `SipHash` behind `DefaultHasher`, whose output may change
/// between Rust releases), needs no dependency, and is fast for a few short
/// strings; `0xff` never occurs in UTF-8, so no two label sets share an
/// input. Collisions are possible in principle but irrelevant at the scale
/// of one instance's monitors. Matching Alertmanager means an alert sent to
/// it, or to a webhook consumer, shows the fingerprint those tools compute.
/// Printed as 16 hex digits, as Alertmanager prints it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Fingerprint(u64);

impl Fingerprint {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    const SEPARATOR: u8 = 0xff;

    /// The fingerprint of `labels`.
    #[must_use]
    pub fn of(labels: &Labels) -> Self {
        let mut hash = Self::OFFSET;
        let mut add = |bytes: &[u8]| {
            for &byte in bytes {
                hash ^= u64::from(byte);
                hash = hash.wrapping_mul(Self::PRIME);
            }
        };
        // A BTreeMap iterates in byte order of the names, as Go's sort does.
        for (name, value) in labels {
            add(name.as_bytes());
            add(&[Self::SEPARATOR]);
            add(value.as_bytes());
            add(&[Self::SEPARATOR]);
        }
        Self(hash)
    }

    /// The hash as a number, for storage.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }

    /// A fingerprint read back from storage.
    pub(crate) const fn from_stored(hash: u64) -> Self {
        Self(hash)
    }
}

impl fmt::Display for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:016x}", self.0)
    }
}

/// The labels of `monitor`'s alerts: its own labels plus `alertname`,
/// `monitor` (its name) and `kind` (its check kind, as in the config).
///
/// The reserved names win over a monitor label of the same name; the config
/// rejects such labels anyway ([`valycheck_core::RESERVED_LABELS`]).
#[must_use]
pub fn alert_labels(monitor: &Monitor) -> Labels {
    let mut labels = monitor.labels.clone();
    for (name, value) in [
        ("alertname", ALERTNAME_DOWN),
        ("monitor", monitor.name.as_str()),
        ("kind", check_kind(&monitor.check)),
    ] {
        labels.insert(name.to_owned(), value.to_owned());
    }
    labels
}

const fn check_kind(check: &Check) -> &'static str {
    match check {
        Check::Http(_) => "http",
        Check::Tcp(_) => "tcp",
        Check::Dns(_) => "dns",
        Check::Ping(_) => "ping",
        Check::Push(_) => "push",
        Check::Postgres(_) => "postgres",
        Check::Mysql(_) => "mysql",
        Check::Redis(_) => "redis",
        Check::Docker(_) => "docker",
        Check::Smtp(_) => "smtp",
        Check::Snmp(_) => "snmp",
        Check::Mqtt(_) => "mqtt",
        Check::WebSocket(_) => "websocket",
    }
}

/// One alert: a monitor down from `started_at`, until `ended_at` once
/// resolved.
///
/// The fingerprint is computed from the labels when the alert is built, and
/// the state and end time change together in [`Alert::resolve`], so neither
/// can drift from the other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    labels: Labels,
    annotations: Annotations,
    started_at: Timestamp,
    ended_at: Option<Timestamp>,
    fingerprint: Fingerprint,
}

impl Alert {
    /// A firing alert for `monitor`, down since `at`, with a `summary`
    /// annotation.
    #[must_use]
    pub fn firing(monitor: &Monitor, at: Timestamp) -> Self {
        let labels = alert_labels(monitor);
        let summary = format!("{} is down", monitor.name);
        Self {
            fingerprint: Fingerprint::of(&labels),
            labels,
            annotations: Annotations::from([("summary".to_owned(), summary)]),
            started_at: at,
            ended_at: None,
        }
    }

    /// An alert read back from storage. The fingerprint is computed from
    /// the labels again, never trusted from the row.
    pub(crate) fn restore(
        labels: Labels,
        annotations: Annotations,
        started_at: Timestamp,
        ended_at: Option<Timestamp>,
    ) -> Self {
        Self {
            fingerprint: Fingerprint::of(&labels),
            labels,
            annotations,
            started_at,
            ended_at: ended_at.map(|end| end.max(started_at)),
        }
    }

    /// Ends the alert at `at` (or at its start, if `at` is earlier). A
    /// resolved alert keeps its first end time.
    ///
    /// Besides a transition out of down, the caller resolves an open alert
    /// when its monitor enters maintenance, is paused or is removed, since
    /// none of those emits a transition.
    pub fn resolve(&mut self, at: Timestamp) {
        if self.ended_at.is_none() {
            self.ended_at = Some(at.max(self.started_at));
        }
    }

    /// Adds or replaces the annotation `name`.
    #[must_use]
    pub fn with_annotation(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.annotations.insert(name.into(), value.into());
        self
    }

    /// The labels: the alert's identity, and what routes match.
    #[must_use]
    pub const fn labels(&self) -> &Labels {
        &self.labels
    }

    /// The annotations.
    #[must_use]
    pub const fn annotations(&self) -> &Annotations {
        &self.annotations
    }

    /// Firing until resolved.
    #[must_use]
    pub const fn state(&self) -> AlertState {
        match self.ended_at {
            None => AlertState::Firing,
            Some(_) => AlertState::Resolved,
        }
    }

    /// When the monitor went down.
    #[must_use]
    pub const fn started_at(&self) -> Timestamp {
        self.started_at
    }

    /// When the monitor came back; `None` while firing.
    #[must_use]
    pub const fn ended_at(&self) -> Option<Timestamp> {
        self.ended_at
    }

    /// The fingerprint of the labels.
    #[must_use]
    pub const fn fingerprint(&self) -> Fingerprint {
        self.fingerprint
    }
}

/// The alert `transition` produces for `monitor`, given its `open` alert.
///
/// - A transition to down fires a new alert, unless one is already firing.
/// - A transition from down resolves the open alert; with none open there
///   is nothing to resolve.
/// - Any other transition produces nothing.
#[must_use]
pub fn on_transition(
    monitor: &Monitor,
    transition: &Transition,
    open: Option<&Alert>,
) -> Option<Alert> {
    let firing = open.filter(|alert| alert.state() == AlertState::Firing);
    match (Change::of(transition)?, firing) {
        (Change::Fire, None) => Some(Alert::firing(monitor, transition.at)),
        (Change::Resolve, Some(alert)) => {
            let mut resolved = alert.clone();
            resolved.resolve(transition.at);
            Some(resolved)
        }
        (Change::Fire, Some(_)) | (Change::Resolve, None) => None,
    }
}

#[cfg(test)]
mod tests {
    use valycheck_core::{Health, Labels, Monitor, Outcome, Verdict, step};

    use super::*;

    fn monitor() -> Monitor {
        let toml = r#"
name = "api"
interval = "30s"
retries = 1
labels = { team = "core", env = "prod" }
check = { tcp = { host = "api", port = 443 } }
"#;
        toml::from_str(toml).unwrap()
    }

    fn at(secs: i64) -> Timestamp {
        Timestamp::from_second(secs.checked_add(1_800_000_000).unwrap()).unwrap()
    }

    fn labels(pairs: &[(&str, &str)]) -> Labels {
        pairs.iter().map(|&(k, v)| (k.to_owned(), v.to_owned())).collect()
    }

    #[test]
    fn fingerprint_matches_prometheus() {
        // The vectors of Prometheus' model/signature_test.go.
        assert_eq!(Fingerprint::of(&Labels::new()).get(), 14_695_981_039_346_656_037);
        let ls = labels(&[("name", "garland, briggs"), ("fear", "love is not enough")]);
        assert_eq!(Fingerprint::of(&ls).get(), 5_799_056_148_416_392_346);
    }

    #[test]
    fn fingerprint_is_stable_across_restarts() {
        // A constant, not a value computed in this process: a change to the
        // hash, the label set or their order fails here, not in production
        // as a flood of duplicate notifications after an upgrade.
        let alert = Alert::firing(&monitor(), at(0));
        assert_eq!(alert.fingerprint().to_string(), "05c5f7a45da7a9a5");
        assert_eq!(alert.fingerprint(), Fingerprint::of(alert.labels()));
    }

    #[test]
    fn fingerprint_depends_on_every_label_and_nothing_else() {
        let base = labels(&[("a", "1"), ("b", "2")]);
        let fp = Fingerprint::of(&base);
        for other in [
            labels(&[("a", "1"), ("b", "3")]),
            labels(&[("a", "1")]),
            labels(&[("a", "1"), ("b", "2"), ("c", "")]),
            labels(&[("a", "1b"), ("", "2")]),
        ] {
            assert_ne!(Fingerprint::of(&other), fp, "{other:?}");
        }
        let annotated = Alert::firing(&monitor(), at(0)).with_annotation("description", "x");
        assert_eq!(annotated.fingerprint(), Alert::firing(&monitor(), at(5)).fingerprint());
    }

    #[test]
    fn labels_are_the_monitors_plus_the_reserved_ones() {
        let alert = Alert::firing(&monitor(), at(0));
        let expected = labels(&[
            ("alertname", "MonitorDown"),
            ("env", "prod"),
            ("kind", "tcp"),
            ("monitor", "api"),
            ("team", "core"),
        ]);
        assert_eq!(alert.labels(), &expected);
        assert_eq!(alert.annotations()["summary"], "api is down");
        assert_eq!(alert.state(), AlertState::Firing);
    }

    #[test]
    fn every_label_alerts_set_is_reserved_for_monitors() {
        let mut unlabelled = monitor();
        unlabelled.labels.clear();
        for name in alert_labels(&unlabelled).keys() {
            assert!(valycheck_core::RESERVED_LABELS.contains(&name.as_str()), "{name}");
        }
    }

    fn transition(from: Health, to: Health) -> Transition {
        Transition { from, to, at: at(60) }
    }

    #[test]
    fn only_transitions_into_and_out_of_down_change_alerts() {
        let pending = Health::Pending { attempt: 1 };
        let cases = [
            (Health::Up, Health::Down, Some(Change::Fire)),
            (pending, Health::Down, Some(Change::Fire)),
            (Health::Down, Health::Up, Some(Change::Resolve)),
            (Health::Down, pending, Some(Change::Resolve)),
            (Health::Up, pending, None),
            (pending, Health::Up, None),
        ];
        for (from, to, expected) in cases {
            assert_eq!(Change::of(&transition(from, to)), expected, "{from:?} -> {to:?}");
        }
    }

    #[test]
    fn fires_once_and_resolves_once() {
        let m = monitor();
        let fired = on_transition(&m, &transition(Health::Up, Health::Down), None).unwrap();
        assert_eq!(fired.started_at(), at(60));
        assert_eq!(on_transition(&m, &transition(Health::Up, Health::Down), Some(&fired)), None);

        let back = Transition { from: Health::Down, to: Health::Up, at: at(300) };
        let resolved = on_transition(&m, &back, Some(&fired)).unwrap();
        assert_eq!(resolved.state(), AlertState::Resolved);
        assert_eq!(resolved.started_at(), at(60));
        assert_eq!(resolved.ended_at(), Some(at(300)));
        assert_eq!(resolved.fingerprint(), fired.fingerprint());
        assert_eq!(on_transition(&m, &back, Some(&resolved)), None);
        assert_eq!(on_transition(&m, &back, None), None);
    }

    #[test]
    fn a_recovery_while_pending_never_notifies() {
        // Drive the real state machine: up, one failure (pending), pass.
        let m = monitor();
        let fail = Outcome {
            verdict: Verdict::Down { reason: "refused".to_owned() },
            latency: None,
            cert_expires_at: None,
        };
        let pass = Outcome { verdict: Verdict::Up, latency: None, cert_expires_at: None };
        let mut health = Health::Up;
        let mut alerts = Vec::new();
        for (secs, outcome) in [(0, &fail), (30, &pass)] {
            let (next, transition) = step(health, outcome, m.retries, at(secs));
            health = next;
            if let Some(t) = transition {
                alerts.extend(on_transition(&m, &t, None));
            }
        }
        assert_eq!(health, Health::Up);
        assert_eq!(alerts, Vec::<Alert>::new());
    }

    #[test]
    fn resolve_keeps_the_first_end_and_never_ends_before_the_start() {
        let mut alert = Alert::firing(&monitor(), at(60));
        alert.resolve(at(0));
        assert_eq!(alert.ended_at(), Some(at(60)));
        alert.resolve(at(600));
        assert_eq!(alert.ended_at(), Some(at(60)));
    }
}
