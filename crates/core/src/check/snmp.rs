use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};

use super::Host;
use crate::{Cmp, ParseError};

/// An SNMP v2c `GET` of `oid` from the agent at `host:port`: up when the
/// agent answers with a value for it that meets `expect`, if set.
///
/// The community string is SNMP v2c's password, so [`fmt::Debug`] shows it
/// as `***`.
///
/// [`Serialize`] writes the community in clear: that is the form the store keeps, and
/// it is the one use a check's serialization is for (see the decision on
/// [`redact_url`](crate::redact_url)).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnmpCheck {
    /// The agent's host name or IP address.
    pub host: Host,
    /// The agent's UDP port; 161 when left out.
    #[serde(default = "default_snmp_port")]
    pub port: u16,
    /// The community string; `public` when left out.
    #[serde(default = "default_community")]
    pub community: String,
    /// The object to read, such as `1.3.6.1.2.1.1.3.0` (sysUpTime).
    pub oid: Oid,
    /// The condition the value must meet; any value will do when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<SnmpExpect>,
}

impl SnmpCheck {
    /// The port of a check that does not set one.
    pub const DEFAULT_PORT: u16 = 161;
    /// The community of a check that does not set one.
    pub const DEFAULT_COMMUNITY: &str = "public";
}

const fn default_snmp_port() -> u16 {
    SnmpCheck::DEFAULT_PORT
}

fn default_community() -> String {
    SnmpCheck::DEFAULT_COMMUNITY.to_owned()
}

impl fmt::Debug for SnmpCheck {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { host, port, community: _, oid, expect } = self;
        f.debug_struct("SnmpCheck")
            .field("host", host)
            .field("port", port)
            .field("community", &"***")
            .field("oid", oid)
            .field("expect", expect)
            .finish()
    }
}

/// The condition an SNMP value must meet: it compares to `value` with `op`,
/// as a JSON pointer assertion's value does.
///
/// Integers, counters, gauges and time ticks read as numbers, an octet
/// string as text (as `0x` and hex digits when it is not UTF-8), an object
/// identifier or IP address in its dotted form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnmpExpect {
    /// How to compare; equality when left out.
    #[serde(default)]
    pub op: Cmp,
    /// The value to compare with.
    pub value: serde_json::Value,
}

/// An SNMP object identifier, written dotted: `1.3.6.1.2.1.1.3.0` (a
/// leading `.` is accepted and dropped).
///
/// It has two to [`Oid::MAX_ARCS`] arcs, the first 0, 1 or 2 and, under 0 or 1, the
/// second below 40, as BER can encode it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Oid(Vec<u32>);

impl Oid {
    /// The most arcs an OID may have in SNMP (RFC 3416), so an agent could
    /// not answer for a longer one.
    pub const MAX_ARCS: usize = 128;

    /// The arcs, in order.
    #[must_use = "reading the arcs has no effect on its own"]
    pub fn arcs(&self) -> &[u32] {
        &self.0
    }
}

impl FromStr for Oid {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let err = |reason: &str| ParseError::new("OID", s, reason);
        let dotted = s.strip_prefix('.').unwrap_or(s);
        let arcs = dotted
            .split('.')
            .map(|arc| {
                if arc.is_empty() || !arc.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(err("expected numbers separated by dots, as in 1.3.6.1.2.1.1.3.0"));
                }
                arc.parse::<u32>().map_err(|_| err("an arc is above 4294967295"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        match arcs.as_slice() {
            [] | [_] => Err(err("it needs at least two arcs")),
            _ if arcs.len() > Self::MAX_ARCS => {
                Err(err(&format!("it has more than {} arcs", Self::MAX_ARCS)))
            }
            [first, ..] if *first > 2 => Err(err("the first arc must be 0, 1 or 2")),
            [first, second, ..] if *first < 2 && *second >= 40 => {
                Err(err("under 0 or 1, the second arc must be below 40"))
            }
            _ => Ok(Self(arcs)),
        }
    }
}

impl fmt::Display for Oid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut arcs = self.0.iter();
        if let Some(first) = arcs.next() {
            write!(f, "{first}")?;
        }
        arcs.try_for_each(|arc| write!(f, ".{arc}"))
    }
}

crate::parse::serde_via_string!(Oid);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check::{Check, parse_check as check};

    #[test]
    fn snmp_checks_deserialize_with_their_defaults_and_round_trip() {
        let Check::Snmp(snmp) = check(r#"snmp = { host = "switch", oid = ".1.3.6.1.2.1.1.3.0" }"#)
        else {
            panic!("not snmp");
        };
        assert_eq!((snmp.port, snmp.community.as_str()), (161, "public"));
        assert_eq!(snmp.oid.arcs(), [1, 3, 6, 1, 2, 1, 1, 3, 0]);
        assert_eq!(snmp.expect, None);
        let text = r#"snmp = { host = "h", port = 1161, community = "c", oid = "1.3.6.1.2.1.2.2.1.8.1", expect = { op = "ge", value = 1 } }"#;
        let parsed = check(text);
        assert_eq!(parsed.kind(), "snmp");
        assert_eq!(check(&toml::to_string(&parsed).unwrap()), parsed);
        let Check::Snmp(snmp) = parsed else { panic!("not snmp") };
        assert_eq!(snmp.expect, Some(SnmpExpect { op: Cmp::Ge, value: 1.into() }));
        assert!(
            toml::from_str::<Check>(r#"snmp = { host = "h", oid = "1.3", version = 1 }"#).is_err()
        );
    }

    #[test]
    fn snmp_communities_are_redacted_in_debug_output() {
        let snmp = check(r#"snmp = { host = "h", community = "s3cret", oid = "1.3.6" }"#);
        let shown = format!("{snmp:?}");
        assert!(!shown.contains("s3cret") && shown.contains("***"), "{shown}");
    }

    #[test]
    fn oids_have_at_most_max_arcs() {
        let oid = |arcs: usize| format!("1.3{}", ".0".repeat(arcs - 2));
        assert_eq!(oid(Oid::MAX_ARCS).parse::<Oid>().unwrap().arcs().len(), Oid::MAX_ARCS);
        let err = oid(Oid::MAX_ARCS + 1).parse::<Oid>().unwrap_err().to_string();
        assert!(err.ends_with(&format!("it has more than {} arcs", Oid::MAX_ARCS)), "{err}");
    }

    #[test]
    fn oids_parse_and_display_dotted() {
        for (text, shown) in [
            ("1.3.6.1.2.1.1.3.0", "1.3.6.1.2.1.1.3.0"),
            (".1.3.6.1", "1.3.6.1"),
            ("0.39", "0.39"),
            ("2.999.4294967295", "2.999.4294967295"),
        ] {
            assert_eq!(text.parse::<Oid>().unwrap().to_string(), shown);
        }
        for bad in [
            "",
            ".",
            "1",
            "1.",
            "1..3",
            "3.1",
            "1.40",
            "a.b",
            "1.3.-6",
            "1.3.+6",
            "1.4294967296",
            " 1.3",
        ] {
            let err = bad.parse::<Oid>().expect_err(bad).to_string();
            assert!(err.starts_with(&format!("invalid OID `{bad}`")), "{err}");
        }
    }
}
