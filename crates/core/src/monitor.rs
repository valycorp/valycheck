use std::{borrow::Cow, collections::BTreeMap, fmt, time::Duration};

use serde::Deserialize;

use crate::{Check, Interval};

/// A monitor's labels, which routes match to pick receivers.
pub type Labels = BTreeMap<String, String>;

/// The label names valycheck sets itself on alerts and metrics, which a
/// monitor's own labels may not use: `alertname`, `monitor` and `kind` on
/// alerts, `monitor`, `kind` and `state` on `/metrics/monitors`.
pub const RESERVED_LABELS: [&str; 4] = ["alertname", "kind", "monitor", "state"];

/// `name` as a Prometheus label name: every character but ASCII letters,
/// digits and `_` becomes `_`, and a leading digit (or an empty name) gets a
/// `_` in front.
#[must_use]
pub fn label_name(name: &str) -> Cow<'_, str> {
    let valid = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let starts_well = name.chars().next().is_some_and(|c| !c.is_ascii_digit());
    if starts_well && name.chars().all(valid) {
        return Cow::Borrowed(name);
    }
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
pub fn check_labels(labels: &Labels) -> Result<(), String> {
    let mut seen: BTreeMap<Cow<'_, str>, &str> = BTreeMap::new();
    for name in labels.keys() {
        if name.is_empty() {
            return Err("a label name must not be empty".to_owned());
        }
        let metric = label_name(name);
        let shown = if metric == name.as_str() {
            format!("label `{name}`")
        } else {
            format!("label `{name}` (`{metric}` in metrics)")
        };
        if RESERVED_LABELS.contains(&metric.as_ref()) {
            return Err(format!("{shown} is reserved; alerts and metrics set it themselves"));
        }
        if metric.starts_with("__") {
            return Err(format!("{shown} is reserved: names starting with `__` are Prometheus'"));
        }
        if let Some(other) = seen.insert(metric.clone(), name) {
            return Err(format!("labels `{other}` and `{name}` are both `{metric}` in metrics"));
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
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// The identifier as text.
    #[must_use]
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
/// Deserializing builds a [`Source::File`] monitor whose id is its name, so
/// neither `id` nor `source` may appear in the file. Unknown fields are
/// rejected and the name must not be blank.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "MonitorDef")]
pub struct Monitor {
    /// The stable identifier.
    pub id: MonitorId,
    /// The name shown in the UI and in alerts.
    pub name: String,
    /// How often the check runs.
    pub interval: Interval,
    /// Failures tolerated (as [`crate::Health::Pending`]) before the monitor is down.
    pub retries: u8,
    /// Labels for routing and metrics.
    pub labels: Labels,
    /// Where the monitor was defined.
    pub source: Source,
    /// Whether its badges (`/badge/<id>/...`) are served to anyone. Off by
    /// default, so a monitor's name is never public unless chosen.
    pub badges: bool,
    /// What to check.
    pub check: Check,
}

/// The shortest interval a monitor may run at.
pub const MIN_INTERVAL: Duration = Duration::from_secs(1);

impl Monitor {
    /// Checks the rules a monitor's types cannot carry on their own: the
    /// interval is at least [`MIN_INTERVAL`], the check passes
    /// [`Check::check_rules`] and the labels pass
    /// [`check_labels`] (no reserved name, no `__` prefix, no two labels
    /// with the same Prometheus name). `valycheck.toml` and the web forms
    /// both apply them, so a monitor breaks them nowhere.
    ///
    /// # Errors
    ///
    /// A sentence naming the rule broken, such as
    /// `interval 500ms is below the minimum of 1s`.
    pub fn check_rules(&self) -> Result<(), String> {
        if self.interval.as_duration() < MIN_INTERVAL {
            return Err(format!("interval {} is below the minimum of 1s", self.interval));
        }
        self.check.check_rules()?;
        check_labels(&self.labels)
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
    type Error = String;

    fn try_from(def: MonitorDef) -> Result<Self, Self::Error> {
        if def.name.trim().is_empty() {
            return Err("monitor name must not be blank".to_owned());
        }
        Ok(Self {
            id: MonitorId::new(def.name.clone()),
            name: def.name,
            interval: def.interval,
            retries: def.retries,
            labels: def.labels,
            source: Source::File,
            badges: def.badges,
            check: def.check,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Assertion, Cmp, HttpCheck, Method, RecordType, StatusRange, TlsPolicy};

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
            check: Check::Http(HttpCheck {
                url: "https://api.example.com/health".to_owned(),
                method: Method::Get,
                headers: BTreeMap::new(),
                timeout: "10s".parse().unwrap(),
                tls: TlsPolicy::Verify,
                assertions: vec![
                    Assertion::Status("2xx".parse().unwrap()),
                    Assertion::BodyContains("ok".to_owned()),
                ],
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
check = { push = { token = "s3cret", grace = "5m" } }

[[monitor]]
name = "container"
interval = "1m"
check = { docker = { container = "web", host = "tcp://127.0.0.1:2375" } }
"#;

    #[test]
    fn every_check_kind_and_assertion_deserializes() {
        let monitors = parse(EVERY_KIND).unwrap();
        let checks: Vec<_> = monitors.into_iter().map(|m| m.check).collect();
        let [
            Check::Http(http),
            Check::Tcp(tcp),
            Check::Dns(dns),
            Check::Ping(ping),
            Check::Push(push),
            Check::Docker(docker),
        ] = checks.as_slice()
        else {
            panic!("unexpected checks: {checks:?}");
        };
        assert_eq!(http.method, Method::Head);
        assert_eq!(http.tls, TlsPolicy::Insecure);
        assert_eq!(http.assertions.len(), 6);
        assert_eq!(
            http.assertions[3],
            Assertion::JsonPointer {
                pointer: "/count".to_owned(),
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
        assert_eq!(docker.host, crate::DockerHost::Tcp("127.0.0.1:2375".to_owned()));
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
    fn check_rules_reject_short_intervals_and_reserved_labels() {
        let mut monitor = parse_one(PLAN_EXAMPLE);
        assert_eq!(monitor.check_rules(), Ok(()));
        monitor.interval = "1s".parse().unwrap();
        assert_eq!(monitor.check_rules(), Ok(()));
        monitor.interval = "500ms".parse().unwrap();
        assert_eq!(
            monitor.check_rules(),
            Err("interval 500ms is below the minimum of 1s".to_owned())
        );
        monitor.interval = "30s".parse().unwrap();
        for label in RESERVED_LABELS {
            let mut labelled = monitor.clone();
            labelled.labels.insert(label.to_owned(), "x".to_owned());
            let err = labelled.check_rules().unwrap_err();
            assert!(err.contains(&format!("label `{label}` is reserved")), "{err}");
        }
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
            "[[monitor]]\nname = \"a\"\ninterval = \"30s\"\ncheck = { http = { url = \"u\", timout = \"1s\" } }",
            &["unknown field `timout`", "`timeout`"],
        );
        assert_rejected(
            "[[monitor]]\nname = \"a\"\ninterval = \"30s\"\ncheck = { htp = { url = \"u\" } }",
            &["unknown variant `htp`", "`http`", "`push`"],
        );
        assert_rejected(
            "[[monitor]]\nname = \"a\"\ninterval = \"30s\"\ncheck = { http = { url = \"u\", assert = [{ status_code = \"2xx\" }] } }",
            &["unknown variant `status_code`", "`status`"],
        );
        assert_rejected(
            "[[monitor]]\nname = \"a\"\ninterval = \"30s\"\ncheck = { http = { url = \"u\", assert = [{ response_time = { max = \"1s\", min = \"0s\" } }] } }",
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
            let err = check_labels(&labels(names)).unwrap_err();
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
            "[[monitor]]\nname = \"a\"\ninterval = \"30s\"\ncheck = { http = { url = \"u\", assert = [{ status = \"2xy\" }] } }",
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
            "[[monitor]]\nname = \"a\"\ninterval = \"30s\"\ncheck = { http = { url = \"u\", method = \"get\" } }",
            &["unknown variant `get`", "`GET`"],
        );
        assert_rejected(
            "[[monitor]]\nname = \"a\"\ninterval = \"30s\"",
            &["missing field `check`"],
        );
    }
}
