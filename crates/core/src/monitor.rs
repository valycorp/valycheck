use std::{collections::BTreeMap, fmt, time::Duration};

use serde::Deserialize;

use crate::{Check, Interval};

/// A monitor's labels, which routes match to pick receivers.
pub type Labels = BTreeMap<String, String>;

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
    /// What to check.
    pub check: Check,
}

/// The shortest interval a monitor may run at.
pub const MIN_INTERVAL: Duration = Duration::from_secs(1);

/// The labels alerts set themselves (`alertname`, `monitor`, `kind`), so a
/// monitor may not set them.
pub const RESERVED_LABELS: [&str; 3] = ["alertname", "monitor", "kind"];

impl Monitor {
    /// Checks the rules a monitor's types cannot carry on their own: the
    /// interval is at least [`MIN_INTERVAL`] and no label is reserved
    /// ([`RESERVED_LABELS`]). `valycheck.toml` and the web forms both apply
    /// them, so a monitor breaks them nowhere.
    ///
    /// # Errors
    ///
    /// A sentence naming the rule broken, such as
    /// `interval 500ms is below the minimum of 1s`.
    pub fn check_rules(&self) -> Result<(), String> {
        if self.interval.as_duration() < MIN_INTERVAL {
            return Err(format!("interval {} is below the minimum of 1s", self.interval));
        }
        if let Some(label) = RESERVED_LABELS.iter().find(|l| self.labels.contains_key(**l)) {
            return Err(format!("label `{label}` is reserved; alerts set it themselves"));
        }
        Ok(())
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
