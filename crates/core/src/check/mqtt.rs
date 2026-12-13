use std::fmt;

use serde::{Deserialize, Serialize};

use super::{TlsPolicy, default_timeout, redact_url, url_host, url_scheme};
use crate::{Interval, RuleError};

/// A connection to an MQTT broker that accepts it and, when it has a
/// [`MqttSubscription`], delivers a message on that topic (a retained one
/// counts) within the timeout.
///
/// `url` is `mqtt://[username[:password]@]host[:port]`, or `mqtts://` for
/// TLS, so it may hold a password: [`fmt::Debug`] shows it as [`redact_url`]
/// does. It is set only through [`MqttCheck::new`], deserializing included,
/// so it always has one of those schemes.
///
/// [`Serialize`] writes the URL in clear: that is the form the store keeps, and
/// it is the one use a check's serialization is for (see the decision on
/// [`redact_url`]).
///
/// In TOML the subscription's fields sit beside the others, as `topic` and
/// `contains`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "MqttDef", into = "MqttDef")]
pub struct MqttCheck {
    url: String,
    /// The topic to wait for a message on; when left out the check only
    /// connects.
    pub subscription: Option<MqttSubscription>,
    /// How long connecting and waiting for the message may take together; 10
    /// seconds when left out.
    pub timeout: Interval,
    /// Whether to verify an `mqtts://` broker's certificate; verified when
    /// left out.
    pub tls: TlsPolicy,
}

impl MqttCheck {
    /// The timeout of a check that does not set one: 10 seconds.
    pub const DEFAULT_TIMEOUT: Interval = super::DEFAULT_TIMEOUT;

    /// A check that connects to the broker at `url` and subscribes to
    /// nothing, with the default timeout and a verified certificate.
    ///
    /// # Errors
    ///
    /// `url` is not `mqtt://` or `mqtts://`, or names no host; the error
    /// shows it as [`redact_url`] does.
    pub fn new(url: String) -> Result<Self, RuleError> {
        url_scheme(&url, &["mqtt", "mqtts"])?;
        url_host(&url)?;
        Ok(Self { url, subscription: None, timeout: Self::DEFAULT_TIMEOUT, tls: TlsPolicy::Verify })
    }

    /// The broker's URL.
    #[must_use = "reading the URL has no effect on its own"]
    pub fn url(&self) -> &str {
        &self.url
    }
}

impl fmt::Debug for MqttCheck {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { url, subscription, timeout, tls } = self;
        f.debug_struct("MqttCheck")
            .field("url", &redact_url(url))
            .field("subscription", subscription)
            .field("timeout", timeout)
            .field("tls", tls)
            .finish()
    }
}

/// What an MQTT check waits for: a message on `topic`, a valid MQTT topic
/// filter (`+` and `#` wildcards allowed), whose payload holds `contains`
/// when that is set.
///
/// It is built only through [`MqttSubscription::new`], so its topic always
/// follows the topic-filter rules, and text to look for always comes with a
/// topic to read it from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MqttSubscription {
    topic: String,
    contains: Option<String>,
}

impl MqttSubscription {
    /// The longest topic filter MQTT allows, in bytes (MQTT section 4.7.3):
    /// its length travels as a two-byte prefix, so a broker cannot receive a
    /// longer one.
    pub const MAX_TOPIC_BYTES: u16 = u16::MAX;

    /// A subscription to `topic` whose message payload must hold `contains`
    /// (any message will do when it is `None`).
    ///
    /// # Errors
    ///
    /// The rule `topic` breaks: it is empty, longer than
    /// [`Self::MAX_TOPIC_BYTES`], holds a NUL, or uses `#` or `+` other than as a whole level (`#` only last).
    pub fn new(topic: String, contains: Option<String>) -> Result<Self, RuleError> {
        topic_rules(&topic)?;
        Ok(Self { topic, contains })
    }

    /// The subscription a check's optional `topic` and `contains` describe:
    /// none without either.
    ///
    /// # Errors
    ///
    /// `contains` without a `topic`, or a `topic` [`Self::new`] refuses.
    pub fn from_parts(
        topic: Option<String>,
        contains: Option<String>,
    ) -> Result<Option<Self>, RuleError> {
        match (topic, contains) {
            (None, None) => Ok(None),
            (None, Some(_)) => {
                Err(RuleError::new("`contains` needs a `topic` to read messages from"))
            }
            (Some(topic), contains) => Self::new(topic, contains).map(Some),
        }
    }

    /// The topic filter subscribed to.
    #[must_use = "reading the topic filter has no effect on its own"]
    pub fn topic(&self) -> &str {
        &self.topic
    }

    /// Text the message's payload must contain; `None` when any will do.
    #[must_use = "reading the expected text has no effect on its own"]
    pub fn contains(&self) -> Option<&str> {
        self.contains.as_deref()
    }
}

/// Whether `topic` is a valid MQTT topic filter.
fn topic_rules(topic: &str) -> Result<(), RuleError> {
    let err = |reason: &str| Err(RuleError::new(format!("topic `{topic}` {reason}")));
    if topic.is_empty() {
        return Err(RuleError::new("the topic must not be empty"));
    }
    let max = MqttSubscription::MAX_TOPIC_BYTES;
    if topic.len() > usize::from(max) {
        return err(&format!("is longer than {max} bytes"));
    }
    if topic.contains('\0') {
        return err("must not contain a NUL character");
    }
    let mut levels = topic.split('/').peekable();
    while let Some(level) = levels.next() {
        if level.contains('#') && (level != "#" || levels.peek().is_some()) {
            return err("may hold `#` only as its whole last level");
        }
        if level.contains('+') && level != "+" {
            return err("may hold `+` only as a whole level");
        }
    }
    Ok(())
}

/// An MQTT check as written: the subscription's fields flat beside the rest.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MqttDef {
    url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    topic: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    contains: Option<String>,
    #[serde(default = "default_timeout")]
    timeout: Interval,
    #[serde(default)]
    tls: TlsPolicy,
}

impl TryFrom<MqttDef> for MqttCheck {
    type Error = RuleError;

    fn try_from(def: MqttDef) -> Result<Self, Self::Error> {
        let MqttDef { url, topic, contains, timeout, tls } = def;
        let subscription = MqttSubscription::from_parts(topic, contains)?;
        Ok(Self { subscription, timeout, tls, ..Self::new(url)? })
    }
}

impl From<MqttCheck> for MqttDef {
    fn from(check: MqttCheck) -> Self {
        let MqttCheck { url, subscription, timeout, tls } = check;
        let (topic, contains) =
            subscription.map_or((None, None), |sub| (Some(sub.topic), sub.contains));
        Self { url, topic, contains, timeout, tls }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check::{Check, parse_check as check, refused_check as refused};

    #[test]
    fn mqtt_checks_round_trip_with_their_defaults() {
        let Check::Mqtt(plain) = check(r#"mqtt = { url = "mqtt://broker" }"#) else {
            panic!("not mqtt");
        };
        assert_eq!(plain.subscription, None);
        assert_eq!((plain.timeout, plain.tls), (MqttCheck::DEFAULT_TIMEOUT, TlsPolicy::Verify));
        let text = r#"mqtt = { url = "mqtts://u:pw@broker:8884", topic = "a/+/status", contains = "online", timeout = "3s", tls = "insecure" }"#;
        let full = check(text);
        let Check::Mqtt(secure) = &full else { panic!("not mqtt") };
        assert_eq!(secure.tls, TlsPolicy::Insecure);
        let sub = secure.subscription.as_ref().unwrap();
        assert_eq!((sub.topic(), sub.contains()), ("a/+/status", Some("online")));
        assert_eq!(full.kind(), "mqtt");
        let written = toml::to_string(&full).unwrap();
        assert!(written.contains("topic = \"a/+/status\"\ncontains = \"online\""), "{written}");
        assert_eq!(check(&written), full);
        assert!(toml::from_str::<Check>(r#"mqtt = { url = "mqtt://b", query = "x" }"#).is_err());
    }

    #[test]
    fn mqtt_checks_follow_the_topic_rules() {
        for ok in [
            r#"mqtt = { url = "mqtt://broker" }"#,
            r#"mqtt = { url = "mqtt://broker", topic = "a/b" }"#,
            r#"mqtt = { url = "mqtt://broker", topic = "a/+/c", contains = "on" }"#,
            r##"mqtt = { url = "mqtt://broker", topic = "#" }"##,
            r#"mqtt = { url = "mqtt://broker", topic = "a/#" }"#,
            r#"mqtt = { url = "mqtt://broker", topic = "/" }"#,
            r#"mqtt = { url = "mqtts://broker", topic = "a/b", tls = "insecure" }"#,
        ] {
            assert!(toml::from_str::<Check>(ok).is_ok(), "{ok}");
        }
        let err = refused(r#"mqtt = { url = "ws://u:pw@broker" }"#);
        assert!(
            err.contains("URL `ws://u:***@broker` must start with `mqtt://` or `mqtts://`"),
            "{err}"
        );
        for (bad, error) in [
            (
                r#"mqtt = { url = "mqtt://b", contains = "on" }"#,
                "`contains` needs a `topic` to read messages from",
            ),
            (r#"mqtt = { url = "mqtt://b", topic = "" }"#, "the topic must not be empty"),
            (
                r#"mqtt = { url = "mqtt://b", topic = "a/#/c" }"#,
                "topic `a/#/c` may hold `#` only as its whole last level",
            ),
            (
                r#"mqtt = { url = "mqtt://b", topic = "a#" }"#,
                "topic `a#` may hold `#` only as its whole last level",
            ),
            (
                r#"mqtt = { url = "mqtt://b", topic = "a/b+" }"#,
                "topic `a/b+` may hold `+` only as a whole level",
            ),
        ] {
            let err = toml::from_str::<Check>(bad).unwrap_err().to_string();
            assert!(err.contains(error), "{bad}: {err}");
        }
        let nul = MqttSubscription::new("a\0".to_owned(), None).unwrap_err();
        assert_eq!(nul.to_string(), "topic `a\0` must not contain a NUL character");
    }

    #[test]
    fn a_subscription_cannot_hold_text_without_a_topic() {
        assert_eq!(MqttSubscription::from_parts(None, None), Ok(None));
        let err = MqttSubscription::from_parts(None, Some("on".to_owned())).unwrap_err();
        assert_eq!(err.to_string(), "`contains` needs a `topic` to read messages from");
        assert!(MqttSubscription::new("a#".to_owned(), None).is_err());
    }

    #[test]
    fn mqtt_passwords_are_redacted_in_debug_output() {
        let shown = format!("{:?}", check(r#"mqtt = { url = "mqtt://app:s3cret@broker" }"#));
        assert!(!shown.contains("s3cret") && shown.contains("app:***@"), "{shown}");
    }
}
