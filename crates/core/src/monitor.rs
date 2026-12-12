use std::{borrow::Cow, collections::BTreeMap, fmt};

use serde::Deserialize;

use crate::{Check, Interval, RuleError};

/// A monitor's labels, which routes match to pick receivers.
pub type Labels = BTreeMap<String, String>;

/// The label names valycheck sets itself on alerts and metrics, which a
/// monitor's own labels may not use: `alertname`, `monitor` and `kind` on
/// alerts, `monitor`, `kind` and `state` on `/metrics/monitors`.
pub const RESERVED_LABELS: [&str; 4] = ["alertname", "kind", "monitor", "state"];

/// Whether `name` is already a Prometheus label name: ASCII letters, digits
/// and `_`, not empty and not starting with a digit.
#[must_use = "checking a name has no effect on its own"]
pub fn is_label_name(name: &str) -> bool {
    let mut chars = name.chars();
    let valid_start = chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
    valid_start && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// `name` as a Prometheus label name: every character but ASCII letters,
/// digits and `_` becomes `_`, and a leading digit (or an empty name) gets a
/// `_` in front.
///
/// A name that [`is_label_name`] accepts comes back as it is.
#[must_use = "the sanitized name is returned; `name` itself is not changed"]
pub fn label_name(name: &str) -> Cow<'_, str> {
    if is_label_name(name) {
        return Cow::Borrowed(name);
    }
    let valid = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let starts_well = name.chars().next().is_some_and(|c| !c.is_ascii_digit());
    let mut out = String::with_capacity(name.len().saturating_add(1));
    if !starts_well {
        out.push('_');
    }
    out.extend(name.chars().map(|c| if valid(c) { c } else { '_' }));
    Cow::Owned(out)
}

/// Checks a monitor's labels against the names valycheck owns.
///
/// Each name, as [`label_name`] turns it into a Prometheus label, must not
/// be empty, be one of [`RESERVED_LABELS`], start with `__` (Prometheus'
/// own) or equal another label's.
///
/// # Errors
///
/// The first label that breaks a rule, described for people.
pub fn check_labels(labels: &Labels) -> Result<(), RuleError> {
    let mut seen: BTreeMap<Cow<'_, str>, &str> = BTreeMap::new();
    let err = |message: String| -> Result<(), RuleError> { Err(RuleError::new(message)) };
    for name in labels.keys() {
        if name.is_empty() {
            return err("a label name must not be empty".to_owned());
        }
        let metric = label_name(name);
        let shown = if metric == name.as_str() {
            format!("label `{name}`")
        } else {
            format!("label `{name}` (`{metric}` in metrics)")
        };
        if RESERVED_LABELS.contains(&metric.as_ref()) {
            return err(format!("{shown} is reserved; alerts and metrics set it themselves"));
        }
        if metric.starts_with("__") {
            return err(format!("{shown} is reserved: names starting with `__` are Prometheus'"));
        }
        if let Some(other) = seen.insert(metric.clone(), name) {
            return err(format!("labels `{other}` and `{name}` are both `{metric}` in metrics"));
        }
    }
    Ok(())
}

/// A stable identifier for a monitor.
///
/// A monitor declared in `valycheck.toml` is identified by its name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MonitorId(String);

impl MonitorId {
    /// Wraps `id`.
    #[must_use = "the new id is lost if it is dropped"]
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// The identifier as text.
    #[must_use = "reading the id has no effect on its own"]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for MonitorId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Where a monitor was defined.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Source {
    /// Declared in `valycheck.toml`; read-only in the UI.
    File,
    /// Created in the UI; lives only in the database.
    Ui,
}

/// One thing to watch: what to check, how often, and how to label it.
///
/// Its name, interval and labels are set only through [`Monitor::new`], so
/// every monitor meets its rules: the name is not blank, the interval is at
/// least [`MIN_INTERVAL`] and the labels pass [`check_labels`]. Its check
/// carries its own rules (see [`Check`]).
///
/// Deserializing builds a [`Source::File`] monitor whose id is its name, so
/// neither `id` nor `source` may appear in the file. Unknown fields are
/// rejected. A broken rule of the monitor's own (name, interval, labels) is
/// reported with its name; a broken check rule is reported by the check, at
/// its place in the file.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "MonitorDef")]
pub struct Monitor {
    /// The stable identifier.
    pub id: MonitorId,
    name: String,
    interval: Interval,
    /// Failures tolerated (as [`crate::Health::Pending`]) before the monitor is down.
    pub retries: u8,
    labels: Labels,
    /// Where the monitor was defined.
    pub source: Source,
    /// Whether its badges (`/badge/<id>/...`) are served to anyone. Off by
    /// default, so a monitor's name is never public unless chosen.
    pub badges: bool,
    /// What to check.
    pub check: Check,
}

/// A [`Monitor`]'s fields, not yet checked against its rules: what
/// [`Monitor::new`] takes and [`Monitor::into_parts`] gives back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorParts {
    /// The stable identifier.
    pub id: MonitorId,
    /// The name shown in the UI and in alerts; not blank.
    pub name: String,
    /// How often the check runs; at least [`MIN_INTERVAL`].
    pub interval: Interval,
    /// Failures tolerated (as [`crate::Health::Pending`]) before the monitor is down.
    pub retries: u8,
    /// Labels for routing and metrics; they must pass [`check_labels`].
    pub labels: Labels,
    /// Where the monitor was defined.
    pub source: Source,
    /// Whether its badges are served to anyone.
    pub badges: bool,
    /// What to check.
    pub check: Check,
}

/// The shortest interval a monitor may run at.
pub const MIN_INTERVAL: Interval = Interval::from_secs(1);

impl Monitor {
    /// The monitor `parts` describe, once they meet its rules: the name is
    /// not blank, the interval is at least [`MIN_INTERVAL`] and the labels
    /// pass [`check_labels`] (no reserved name, no `__` prefix, no two
    /// labels with the same Prometheus name). Every way of building a
    /// monitor goes through here: the config file, the web form and the
    /// store's rows.
    ///
    /// # Errors
    ///
    /// The rule broken, such as `interval 500ms is below the minimum of 1s`.
    pub fn new(parts: MonitorParts) -> Result<Self, RuleError> {
        let MonitorParts { id, name, interval, retries, labels, source, badges, check } = parts;
        if name.trim().is_empty() {
            return Err(RuleError::new("monitor name must not be blank"));
        }
        if interval < MIN_INTERVAL {
            let message = format!("interval {interval} is below the minimum of {MIN_INTERVAL}");
            return Err(RuleError::new(message));
        }
        check_labels(&labels)?;
        Ok(Self { id, name, interval, retries, labels, source, badges, check })
    }

    /// The monitor's fields, to change and build a monitor from again.
    #[must_use = "the monitor is consumed: dropping its parts drops it"]
    pub fn into_parts(self) -> MonitorParts {
        let Self { id, name, interval, retries, labels, source, badges, check } = self;
        MonitorParts { id, name, interval, retries, labels, source, badges, check }
    }

    /// The name shown in the UI and in alerts; never blank.
    #[must_use = "reading the name has no effect on its own"]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// How often the check runs; at least [`MIN_INTERVAL`].
    #[must_use = "reading the interval has no effect on its own"]
    pub const fn interval(&self) -> Interval {
        self.interval
    }

    /// Labels for routing and metrics; they pass [`check_labels`].
    #[must_use = "reading the labels has no effect on its own"]
    pub const fn labels(&self) -> &Labels {
        &self.labels
    }
}

/// A `[[monitor]]` table as written in `valycheck.toml`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MonitorDef {
    name: String,
    interval: Interval,
    #[serde(default)]
    retries: u8,
    #[serde(default)]
    labels: Labels,
    #[serde(default)]
    badges: bool,
    check: Check,
}

impl TryFrom<MonitorDef> for Monitor {
    type Error = RuleError;

    fn try_from(def: MonitorDef) -> Result<Self, Self::Error> {
        let MonitorDef { name, interval, retries, labels, badges, check } = def;
        let shown = name.clone();
        Self::new(MonitorParts {
            id: MonitorId::new(name.clone()),
            name,
            interval,
            retries,
            labels,
            source: Source::File,
            badges,
            check,
        })
        .map_err(|rule| RuleError::new(format!("monitor `{shown}`: {rule}")))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::{
        Assertion, Cmp, FollowRedirects, HttpCheck, Method, RecordType, StatusRange, TlsPolicy,
    };

    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct File {
        monitor: Vec<Monitor>,
    }

    fn parse(toml: &str) -> Result<Vec<Monitor>, String> {
        toml::from_str::<File>(toml).map(|f| f.monitor).map_err(|e| e.to_string())
    }

    fn parse_one(toml: &str) -> Monitor {
        let mut monitors = parse(toml).unwrap();
        assert_eq!(monitors.len(), 1);
        monitors.remove(0)
    }

    /// The `[[monitor]]` example from `plans/PLAN.md`, verbatim.
    const PLAN_EXAMPLE: &str = r#"
[[monitor]]
name = "api"
interval = "30s"
retries = 2
labels = { team = "core", env = "prod" }
check = { http = { url = "https://api.example.com/health", assert = [{ status = "2xx" }, { body_contains = "ok" }] } }
"#;

    #[test]
    fn plan_example_deserializes() {
        let monitor = parse_one(PLAN_EXAMPLE);
        let expected = Monitor {
            id: MonitorId::new("api"),
            name: "api".to_owned(),
            interval: "30s".parse().unwrap(),
            retries: 2,
            labels: Labels::from([
                ("team".to_owned(), "core".to_owned()),
                ("env".to_owned(), "prod".to_owned()),
            ]),
            source: Source::File,
            badges: false,
            check: Check::Http({
                let mut http = HttpCheck::new("https://api.example.com/health".to_owned()).unwrap();
                http.method = Method::Get;
                http.set_headers(BTreeMap::new()).unwrap();
                http.timeout = "10s".parse().unwrap();
                http.tls = TlsPolicy::Verify;
                http.follow_redirects = FollowRedirects::SameHost;
                http.assertions = vec![
                    Assertion::Status("2xx".parse().unwrap()),
                    Assertion::BodyContains("ok".to_owned()),
                ];
                http
            }),
        };
        assert_eq!(monitor, expected);
    }

    #[test]
    fn badges_are_opt_in() {
        assert!(!parse_one(PLAN_EXAMPLE).badges);
        let toml = "[[monitor]]\nname = \"db\"\ninterval = \"30s\"\nbadges = true\n\
                    check = { tcp = { host = \"db\", port = 5432 } }";
        assert!(parse_one(toml).badges);
    }

    /// One monitor of every check kind, and every assertion kind.
    ///
    /// [`kind_index`] and [`assertion_index`] match without a wildcard, so
    /// a new kind fails to compile there until it is added here too.
    const EVERY_KIND: &str = r#"
[[monitor]]
name = "web"
interval = "1m"
[monitor.check.http]
url = "https://example.com"
method = "HEAD"
headers = { Accept = "text/html" }
timeout = "5s"
tls = "insecure"
assert = [
  { status = "200-204" },
  { body_not_contains = "error" },
  { json_pointer = { pointer = "/status", value = "ok" } },
  { json_pointer = { pointer = "/count", op = "ge", value = 3 } },
  { response_time = { max = "500ms" } },
  { cert_expires_after = { days = 14 } },
  { body_contains = "ok" },
]

[[monitor]]
name = "db"
interval = "30s"
check = { tcp = { host = "db.internal", port = 5432 } }

[[monitor]]
name = "dns"
interval = "5m"
check = { dns = { name = "example.com", record = "AAAA", resolver = "1.1.1.1:53", expected = ["::1"] } }

[[monitor]]
name = "ping"
interval = "1m"
check = { ping = { host = "10.0.0.1", count = 3 } }

[[monitor]]
name = "cron"
interval = "1h"
check = { push = { token = "s3cret-0123456789abcdef", grace = "5m" } }

[[monitor]]
name = "container"
interval = "1m"
check = { docker = { container = "web", host = "tcp://127.0.0.1:2375" } }

[[monitor]]
name = "pg"
interval = "1m"
check = { postgres = { url = "postgres://db/app" } }

[[monitor]]
name = "my"
interval = "1m"
check = { mysql = { url = "mysql://db/app" } }

[[monitor]]
name = "cache"
interval = "1m"
check = { redis = { url = "redis://cache" } }

[[monitor]]
name = "mail"
interval = "1m"
check = { smtp = { host = "mail.example.com", min_cert_days = 14 } }

[[monitor]]
name = "switch"
interval = "1m"
check = { snmp = { host = "switch", oid = "1.3.6.1.2.1.1.3.0" } }

[[monitor]]
name = "broker"
interval = "1m"
check = { mqtt = { url = "mqtt://broker", topic = "home/door", contains = "on" } }

[[monitor]]
name = "socket"
interval = "1m"
check = { websocket = { url = "wss://example.com/ws", send = "ping", expect = "pong" } }
"#;

    /// How many kinds [`Check`] has.
    const KINDS: usize = 13;

    /// `check`'s kind as a number below [`KINDS`].
    const fn kind_index(check: &Check) -> usize {
        match check {
            Check::Http(_) => 0,
            Check::Tcp(_) => 1,
            Check::Dns(_) => 2,
            Check::Ping(_) => 3,
            Check::Push(_) => 4,
            Check::Docker(_) => 5,
            Check::Postgres(_) => 6,
            Check::Mysql(_) => 7,
            Check::Redis(_) => 8,
            Check::Smtp(_) => 9,
            Check::Snmp(_) => 10,
            Check::Mqtt(_) => 11,
            Check::WebSocket(_) => 12,
        }
    }

    /// How many kinds [`Assertion`] has.
    const ASSERTIONS: usize = 6;

    /// `assertion`'s kind as a number below [`ASSERTIONS`].
    const fn assertion_index(assertion: &Assertion) -> usize {
        match assertion {
            Assertion::Status(_) => 0,
            Assertion::BodyContains(_) => 1,
            Assertion::BodyNotContains(_) => 2,
            Assertion::JsonPointer { .. } => 3,
            Assertion::ResponseTime { .. } => 4,
            Assertion::CertExpiresAfter { .. } => 5,
        }
    }

    #[test]
    fn every_check_kind_and_assertion_deserializes() {
        let monitors = parse(EVERY_KIND).unwrap();
        let checks: Vec<_> = monitors.into_iter().map(|m| m.check).collect();
        let kinds: BTreeSet<_> = checks.iter().map(kind_index).collect();
        assert_eq!(kinds, (0..KINDS).collect(), "a check kind is missing from EVERY_KIND");
        let [
            Check::Http(http),
            Check::Tcp(tcp),
            Check::Dns(dns),
            Check::Ping(ping),
            Check::Push(push),
            Check::Docker(docker),
            ..,
        ] = checks.as_slice()
        else {
            panic!("unexpected checks: {checks:?}");
        };
        let assertions: BTreeSet<_> = http.assertions.iter().map(assertion_index).collect();
        assert_eq!(assertions, (0..ASSERTIONS).collect(), "an assertion kind is missing");
        assert_eq!(http.method, Method::Head);
        assert_eq!(http.tls, TlsPolicy::Insecure);
        assert_eq!(
            http.assertions[3],
            Assertion::JsonPointer {
                pointer: "/count".parse().unwrap(),
                op: Cmp::Ge,
                value: serde_json::json!(3),
            }
        );
        assert!(matches!(&http.assertions[2], Assertion::JsonPointer { op: Cmp::Eq, .. }));
        assert_eq!(
            http.assertions[0],
            Assertion::Status(StatusRange::try_from("200-204".to_owned()).unwrap())
        );
        assert_eq!(tcp.port, 5432);
        assert_eq!(dns.record, RecordType::Aaaa);
        assert_eq!(dns.resolver, Some("1.1.1.1:53".parse().unwrap()));
        assert_eq!(ping.count.get(), 3);
        assert_eq!(push.grace, Some("5m".parse().unwrap()));
        assert_eq!(docker.container.as_str(), "web");
        assert_eq!(docker.host, "tcp://127.0.0.1:2375".parse().unwrap());
    }

    #[test]
    fn docker_checks_default_the_host_and_reject_bad_names() {
        let monitor = parse_one(
            "[[monitor]]\nname = \"c\"\ninterval = \"1m\"\ncheck = { docker = { container = \"web\" } }",
        );
        let Check::Docker(docker) = monitor.check else { panic!("not docker: {monitor:?}") };
        assert_eq!(docker.host, crate::DockerHost::default());
        assert_rejected(
            "[[monitor]]\nname = \"c\"\ninterval = \"1m\"\ncheck = { docker = { container = \"../x\" } }",
            &["invalid container name `../x`"],
        );
        assert_rejected(
            "[[monitor]]\nname = \"c\"\ninterval = \"1m\"\ncheck = { docker = { container = \"w\", host = \"/run/docker.sock\" } }",
            &["invalid Docker host"],
        );
    }

    #[test]
    fn new_rejects_short_intervals_reserved_labels_and_blank_names() {
        let parts = parse_one(PLAN_EXAMPLE).into_parts();
        let build = |change: &dyn Fn(&mut MonitorParts)| {
            let mut parts = parts.clone();
            change(&mut parts);
            Monitor::new(parts).map(|m| m.interval()).map_err(|rule| rule.to_string())
        };
        assert_eq!(build(&|_| {}), Ok(Interval::from_secs(30)));
        assert_eq!(build(&|p| p.interval = MIN_INTERVAL), Ok(MIN_INTERVAL));
        assert_eq!(
            build(&|p| p.interval = "500ms".parse().unwrap()),
            Err("interval 500ms is below the minimum of 1s".to_owned())
        );
        for blank in ["", "  "] {
            assert_eq!(
                build(&|p| p.name = blank.to_owned()),
                Err("monitor name must not be blank".to_owned())
            );
        }
        for label in RESERVED_LABELS {
            let err = build(&|p| {
                p.labels.insert(label.to_owned(), "x".to_owned());
            })
            .unwrap_err();
            assert!(err.contains(&format!("label `{label}` is reserved")), "{err}");
        }
    }

    #[test]
    fn every_construction_path_applies_the_monitor_rules() {
        let file = |interval: &str, name: &str, labels: &str| {
            format!(
                "[[monitor]]\nname = \"{name}\"\ninterval = \"{interval}\"\nlabels = {{ {labels} }}\ncheck = {{ tcp = {{ host = \"h\", port = 1 }} }}"
            )
        };
        let parts = |interval: &str, name: &str, label: Option<&str>| MonitorParts {
            id: MonitorId::new("id"),
            name: name.to_owned(),
            interval: interval.parse().unwrap(),
            retries: 0,
            labels: label.map(|l| (l.to_owned(), "x".to_owned())).into_iter().collect(),
            source: Source::Ui,
            badges: false,
            check: Check::Tcp(crate::TcpCheck { host: "h".parse().unwrap(), port: 1 }),
        };
        for (interval, name, label, error) in [
            ("500ms", "api", None, "interval 500ms is below the minimum of 1s"),
            ("30s", "api", Some("kind"), "label `kind` is reserved"),
            ("30s", " ", None, "monitor name must not be blank"),
        ] {
            let built = Monitor::new(parts(interval, name, label)).unwrap_err().to_string();
            assert!(built.contains(error), "{built}");
            let labels = label.map_or_default(|l| format!("{l} = \"x\""));
            assert_rejected(&file(interval, name, &labels), &[error]);
        }
        assert!(Monitor::new(parts("1s", "api", Some("team"))).is_ok());
    }

    #[test]
    fn deserializing_applies_the_monitor_rules() {
        let monitor = |interval: &str, extra: &str| {
            format!(
                "[[monitor]]\nname = \"api\"\ninterval = \"{interval}\"\n{extra}check = {{ tcp = {{ host = \"h\", port = 1 }} }}"
            )
        };
        assert_rejected(
            &monitor("500ms", ""),
            &["monitor `api`: interval 500ms is below the minimum of 1s"],
        );
        assert_rejected(
            &monitor("30s", "labels = { kind = \"x\" }\n"),
            &["label `kind` is reserved"],
        );
        assert_rejected(
            "[[monitor]]\nname = \"db\"\ninterval = \"30s\"\ncheck = { postgres = { url = \"mysql://db\" } }",
            &["URL `mysql://db` must start with `postgres://`"],
        );
        assert_eq!(parse_one(&monitor(&MIN_INTERVAL.to_string(), "")).interval, MIN_INTERVAL);
    }

    #[test]
    fn a_json_pointer_without_a_leading_slash_is_rejected_at_load_time() {
        assert_rejected(
            "[[monitor]]\nname = \"a\"\ninterval = \"30s\"\ncheck = { http = { url = \"http://h\", assert = [{ json_pointer = { pointer = \"status\", value = \"ok\" } }] } }",
            &["invalid JSON pointer `status`", "expected a JSON pointer such as"],
        );
    }

    #[test]
    fn check_round_trips_through_serialize() {
        let monitor = parse_one(PLAN_EXAMPLE);
        let text = toml::to_string(&monitor.check).unwrap();
        let back: Check = toml::from_str(&text).unwrap();
        assert_eq!(back, monitor.check);
    }

    /// Asserts that `toml` fails to parse with an error mentioning each of `needles`.
    fn assert_rejected(toml: &str, needles: &[&str]) {
        let err = parse(toml).expect_err("should be rejected");
        for needle in needles {
            assert!(err.contains(needle), "error lacks {needle:?}:\n{err}");
        }
    }

    #[test]
    fn unknown_fields_are_rejected_with_a_useful_error() {
        let base = r#"check = { tcp = { host = "h", port = 1 } }"#;
        assert_rejected(
            &format!("[[monitor]]\nname = \"a\"\ninterval = \"30s\"\nnotify = [\"x\"]\n{base}"),
            &["unknown field `notify`", "expected one of", "`name`", "`check`"],
        );
        assert_rejected(
            &format!("[[monitor]]\nname = \"a\"\ninterval = \"30s\"\nsource = \"ui\"\n{base}"),
            &["unknown field `source`"],
        );
        assert_rejected(
            "[[monitor]]\nname = \"a\"\ninterval = \"30s\"\ncheck = { http = { url = \"http://h\", timout = \"1s\" } }",
            &["unknown field `timout`", "`timeout`"],
        );
        assert_rejected(
            "[[monitor]]\nname = \"a\"\ninterval = \"30s\"\ncheck = { htp = { url = \"u\" } }",
            &["unknown variant `htp`", "`http`", "`push`"],
        );
        assert_rejected(
            "[[monitor]]\nname = \"a\"\ninterval = \"30s\"\ncheck = { http = { url = \"http://h\", assert = [{ status_code = \"2xx\" }] } }",
            &["unknown variant `status_code`", "`status`"],
        );
        assert_rejected(
            "[[monitor]]\nname = \"a\"\ninterval = \"30s\"\ncheck = { http = { url = \"http://h\", assert = [{ response_time = { max = \"1s\", min = \"0s\" } }] } }",
            &["unexpected keys in table: min", "available keys: max"],
        );
    }

    #[test]
    fn label_names_are_sanitized_to_the_prometheus_charset() {
        for (raw, metric) in [
            ("env", "env"),
            ("_x9", "_x9"),
            ("team-name", "team_name"),
            ("app.kubernetes.io/name", "app_kubernetes_io_name"),
            ("9lives", "_9lives"),
            ("zoné", "zon_"),
            ("", "_"),
        ] {
            assert_eq!(label_name(raw), metric, "{raw:?}");
        }
        assert!(matches!(label_name("env"), Cow::Borrowed(_)));
    }

    fn labels(names: &[&str]) -> Labels {
        names.iter().map(|n| ((*n).to_owned(), "v".to_owned())).collect()
    }

    #[test]
    fn labels_may_not_take_reserved_or_clashing_names() {
        assert_eq!(check_labels(&labels(&["env", "team-name", "9lives"])), Ok(()));
        for (names, error) in [
            (&["kind"][..], "label `kind` is reserved"),
            (&["state"], "label `state` is reserved"),
            (&["alertname"], "label `alertname` is reserved"),
            (&["__name__"], "label `__name__` is reserved: names starting with `__`"),
            (&["_.x"], "label `_.x` (`__x` in metrics) is reserved"),
            (&["a-b", "a.b"], "labels `a-b` and `a.b` are both `a_b` in metrics"),
            (&[""], "a label name must not be empty"),
        ] {
            let err = check_labels(&labels(names)).unwrap_err().to_string();
            assert!(err.starts_with(error), "{names:?}: {err}");
        }
    }

    #[test]
    fn invalid_values_are_rejected_with_a_useful_error() {
        assert_rejected(
            "[[monitor]]\nname = \"a\"\ninterval = \"soon\"\ncheck = { tcp = { host = \"h\", port = 1 } }",
            &["invalid duration `soon`", "\"30s\""],
        );
        assert_rejected(
            "[[monitor]]\nname = \"a\"\ninterval = \"30s\"\ncheck = { http = { url = \"http://h\", assert = [{ status = \"2xy\" }] } }",
            &["invalid status range `2xy`"],
        );
        assert_rejected(
            "[[monitor]]\nname = \" \"\ninterval = \"30s\"\ncheck = { tcp = { host = \"h\", port = 1 } }",
            &["monitor name must not be blank"],
        );
        assert_rejected(
            "[[monitor]]\nname = \"a\"\ninterval = \"30s\"\ncheck = { ping = { host = \"h\", count = 0 } }",
            &["count"],
        );
        assert_rejected(
            "[[monitor]]\nname = \"a\"\ninterval = \"30s\"\ncheck = { http = { url = \"http://h\", method = \"get\" } }",
            &["unknown variant `get`", "`GET`"],
        );
        assert_rejected(
            "[[monitor]]\nname = \"a\"\ninterval = \"30s\"",
            &["missing field `check`"],
        );
    }
}
