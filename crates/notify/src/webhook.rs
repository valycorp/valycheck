//! The webhook receiver: an HTTP POST of Alertmanager's webhook JSON (or
//! the receiver's own `body` template) to a URL.

use std::collections::BTreeMap;
use std::fmt;
use std::time::Duration;

use reqwest::header::{
    CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue, InvalidHeaderName, InvalidHeaderValue,
};
use serde::Deserialize;
use valycheck_core::Interval;

use crate::http::{self, BACKOFF, DEFAULT_TIMEOUT};
use crate::{Context, Notification, Notifier, Secret, SendError, WebhookReceiver};

/// Extra request headers, such as a token, checked when the config loads.
///
/// Values are marked sensitive and never printed by `Debug`.
#[derive(Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(try_from = "BTreeMap<String, String>")]
pub struct Headers(HeaderMap);

impl Headers {
    /// The headers, ready to send.
    #[must_use]
    pub const fn map(&self) -> &HeaderMap {
        &self.0
    }
}

impl fmt::Debug for Headers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.0.keys()).finish()
    }
}

impl TryFrom<BTreeMap<String, String>> for Headers {
    type Error = HeaderError;

    fn try_from(headers: BTreeMap<String, String>) -> Result<Self, Self::Error> {
        let mut map = HeaderMap::new();
        for (name, value) in headers {
            let header = match HeaderName::try_from(name.as_str()) {
                Ok(header) => header,
                Err(source) => return Err(HeaderError::Name { name, source }),
            };
            let mut value = match HeaderValue::try_from(value) {
                Ok(value) => value,
                Err(source) => return Err(HeaderError::Value { name, source }),
            };
            value.set_sensitive(true);
            map.insert(header, value);
        }
        Ok(Self(map))
    }
}

/// Why a header map is not valid [`Headers`]. The message names the header
/// and never quotes its value, which may be a token; the http crate's error
/// is the source.
#[derive(Debug)]
#[non_exhaustive]
pub enum HeaderError {
    /// `name` is not a valid header name.
    Name {
        /// The header name as written.
        name: String,
        /// Why the http crate refused it.
        source: InvalidHeaderName,
    },
    /// The value of header `name` is not a valid header value.
    Value {
        /// The header name as written.
        name: String,
        /// Why the http crate refused the value.
        source: InvalidHeaderValue,
    },
}

impl fmt::Display for HeaderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Name { name, .. } => write!(f, "invalid header name {name:?}"),
            Self::Value { name, .. } => write!(f, "invalid value for header {name:?}"),
        }
    }
}

impl std::error::Error for HeaderError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Name { source, .. } => Some(source),
            Self::Value { source, .. } => Some(source),
        }
    }
}

/// HTTP basic authentication. Set with an `Authorization` header too, it
/// replaces that header.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BasicAuth {
    username: String,
    password: Secret,
}

impl BasicAuth {
    /// A login as `username` with `password`.
    #[must_use]
    pub fn new(username: impl Into<String>, password: Secret) -> Self {
        Self { username: username.into(), password }
    }

    /// The user name.
    #[must_use]
    pub fn username(&self) -> &str {
        &self.username
    }

    /// The password.
    #[must_use]
    pub const fn password(&self) -> &Secret {
        &self.password
    }
}

impl fmt::Debug for BasicAuth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Destructured, so a field added later is a compile error here
        // until someone decides whether it may be printed.
        let Self { username, password } = self;
        f.debug_struct("BasicAuth").field("username", username).field("password", password).finish()
    }
}

impl WebhookReceiver {
    /// How long one attempt may take.
    #[must_use]
    pub fn timeout(&self) -> Duration {
        self.timeout.map_or(DEFAULT_TIMEOUT, Interval::as_duration)
    }
}

/// Sends notifications to one webhook receiver.
#[derive(Debug, Clone)]
pub struct WebhookNotifier {
    receiver: WebhookReceiver,
    external_url: String,
    backoff: Duration,
}

impl WebhookNotifier {
    /// A notifier posting to `receiver`, its bodies linking to
    /// `external_url` (`VALYCHECK_BASE_URL`, empty when unset).
    #[must_use]
    pub fn new(receiver: WebhookReceiver, external_url: impl Into<String>) -> Self {
        Self { receiver, external_url: external_url.into(), backoff: BACKOFF }
    }
}

impl Notifier for WebhookNotifier {
    /// Posts the rendered body as `application/json`, with the receiver's
    /// headers and basic auth.
    async fn notify(&self, notification: &Notification) -> Result<(), SendError> {
        let hook = &self.receiver;
        let body = hook.render(&Context::new(notification, &self.external_url))?;
        let request = |client: &reqwest::Client| {
            let request = client
                .post(hook.url.as_str())
                .header(CONTENT_TYPE, "application/json")
                .headers(hook.headers.map().clone())
                .timeout(hook.timeout())
                .body(body.clone());
            match &hook.basic_auth {
                Some(auth) => request.basic_auth(auth.username(), Some(auth.password().expose())),
                None => request,
            }
        };
        http::post(request, hook.retries, self.backoff).await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use jiff::Timestamp;
    use serde_json::json;
    use tokio_util::sync::CancellationToken;
    use valycheck_core::{Health, Labels, Monitor, Transition};

    use super::*;
    use crate::dispatch::fake::SendHistory;
    use crate::http::fixture;
    use crate::{
        Alert, Alerting, Annotations, Clock, Dispatcher, GroupKey, NamedReceiver, Receiver,
        RouteDef,
    };

    fn at(secs: i64) -> Timestamp {
        Timestamp::from_second(secs.checked_add(1_800_000_000).unwrap()).unwrap()
    }

    /// One alert for `api`, resolved when `resolved`.
    fn notification(resolved: bool) -> Notification {
        let labels = Labels::from([
            ("alertname".into(), "MonitorDown".into()),
            ("monitor".into(), "api".into()),
            ("kind".into(), "http".into()),
        ]);
        let summary = Annotations::from([("summary".into(), "api is down".into())]);
        let alert = Alert::restore(labels, summary, at(0), resolved.then(|| at(90)));
        Notification {
            receiver: "hook".into(),
            group_key: GroupKey::from_stored(r#"1:{monitor="api"}"#.into()),
            group_labels: Labels::from([("monitor".into(), "api".into())]),
            alerts: vec![alert],
        }
    }

    fn receiver(url: &str, extra: &str) -> WebhookReceiver {
        let toml = format!("[[receiver]]\nname = \"hook\"\nwebhook = {{ url = \"{url}\"{extra} }}");
        match parse(&toml).unwrap() {
            Receiver::Webhook(hook) => hook,
            other => panic!("not a webhook: {other:?}"),
        }
    }

    fn parse(toml: &str) -> Result<Receiver, String> {
        #[derive(Debug, Deserialize)]
        struct File {
            receiver: Vec<NamedReceiver>,
        }
        let mut file: File = toml::from_str(toml).map_err(|e| e.to_string())?;
        Ok(file.receiver.remove(0).receiver)
    }

    fn notifier(hook: WebhookReceiver) -> WebhookNotifier {
        WebhookNotifier {
            backoff: Duration::from_millis(1),
            ..WebhookNotifier::new(hook, "https://up.example.com")
        }
    }

    #[tokio::test]
    async fn posts_alertmanagers_webhook_json() {
        let server = fixture::serve(&[]).await;
        let hook = notifier(receiver(&server.url("/hook"), ""));
        hook.notify(&notification(false)).await.unwrap();
        let [request] = server.requests().try_into().unwrap();
        assert_eq!(request.path, "/hook");
        assert_eq!(request.header("content-type"), "application/json");
        assert_eq!(request.header("authorization"), "");
        assert_eq!(
            request.json(),
            json!({
                "version": "4",
                "groupKey": "1:{monitor=\"api\"}",
                "truncatedAlerts": 0,
                "status": "firing",
                "receiver": "hook",
                "groupLabels": { "monitor": "api" },
                "commonLabels": { "alertname": "MonitorDown", "kind": "http", "monitor": "api" },
                "commonAnnotations": { "summary": "api is down" },
                "externalURL": "https://up.example.com",
                "alerts": [{
                    "status": "firing",
                    "labels": { "alertname": "MonitorDown", "kind": "http", "monitor": "api" },
                    "annotations": { "summary": "api is down" },
                    "startsAt": "2027-01-15T08:00:00Z",
                    "endsAt": "0001-01-01T00:00:00Z",
                    "generatorURL": "https://up.example.com",
                    "fingerprint": notification(false).alerts[0].fingerprint().to_string(),
                }],
            })
        );
    }

    #[tokio::test]
    async fn sends_the_body_template_headers_and_basic_auth() {
        let server = fixture::serve(&[]).await;
        let extra = r#", body = '{"text": {{ (status ~ " " ~ commonLabels.monitor) | tojson }}}',
            headers = { "X-Token" = "s3cret", "Content-Type" = "application/vnd.custom+json" },
            basic_auth = { username = "user", password = "pass" }"#
            .replace('\n', "");
        let hook = notifier(receiver(&server.url("/"), &extra));
        hook.notify(&notification(true)).await.unwrap();
        let [request] = server.requests().try_into().unwrap();
        assert_eq!(request.body, r#"{"text": "resolved api"}"#);
        assert_eq!(request.header("x-token"), "s3cret");
        assert_eq!(request.header("content-type"), "application/vnd.custom+json");
        assert_eq!(request.header("authorization"), "Basic dXNlcjpwYXNz");
        // Neither the password nor the header value is printed.
        let debug = format!("{hook:?}");
        assert!(!debug.contains("\"pass\"") && !debug.contains("s3cret"), "{debug}");
    }

    #[tokio::test]
    async fn a_non_2xx_answer_is_a_failed_send() {
        let server = fixture::serve(&[500, 500, 500]).await;
        let hook = notifier(receiver(&server.url("/"), ", retries = 2"));
        let err = hook.notify(&notification(false)).await.unwrap_err();
        assert_eq!(
            err,
            SendError::Rejected {
                message: "HTTP 500 Internal Server Error: answered 500 (after 3 attempts)".into(),
                transient: true,
            }
        );
        assert_eq!(server.requests().len(), 3);
    }

    #[tokio::test]
    async fn a_timeout_is_a_failed_send() {
        let server = fixture::serve(&[]).await;
        let hook = notifier(receiver(&server.url("/hang"), ", timeout = \"200ms\", retries = 0"));
        let err = hook.notify(&notification(false)).await.unwrap_err();
        assert_eq!(err, SendError::Timeout("request timed out".into()));
    }

    #[tokio::test]
    async fn the_dispatcher_logs_a_non_2xx_answer_as_a_failed_send() {
        let server = fixture::serve(&[503]).await;
        let toml = format!(
            "[[receiver]]\nname = \"hook\"\nwebhook = {{ url = \"{}\", retries = 0 }}\n\
             [[route]]\nreceiver = \"hook\"",
            server.url("/")
        );
        #[derive(Deserialize)]
        struct File {
            receiver: Vec<NamedReceiver>,
            route: Vec<RouteDef>,
        }
        let file: File = toml::from_str(&toml).unwrap();
        let alerting = Alerting::new(file.receiver, file.route).unwrap();
        let Some(Receiver::Webhook(hook)) = alerting.receiver("hook").cloned() else {
            panic!("no webhook");
        };
        let store = Arc::new(SendHistory::default());
        let cancel = CancellationToken::new();
        let (dispatcher, handle) = Dispatcher::new(
            alerting.routes().clone(),
            Arc::clone(&store),
            notifier(hook),
            Clock::system(),
            cancel.clone(),
        );
        let task = tokio::spawn(dispatcher.run());
        let monitor: Monitor = toml::from_str(
            "name = \"api\"\ninterval = \"30s\"\ncheck = { tcp = { host = \"h\", port = 1 } }",
        )
        .unwrap();
        // Down for an hour already, so its group is due at once.
        let at = Timestamp::now().checked_sub(jiff::SignedDuration::from_hours(1)).unwrap();
        handle
            .transition(&monitor, Transition { from: Health::Up, to: Health::Down, at })
            .await
            .unwrap();
        store.first().await;
        cancel.cancel();
        task.await.unwrap();
        let sends = store.sends();
        let [send] = sends.as_slice() else { panic!("{sends:?}") };
        assert_eq!(send.receiver, "hook");
        assert_eq!(send.error.as_deref(), Some("HTTP 503 Service Unavailable: answered 503"));
        assert_eq!(send.firing.len(), 1);
    }

    #[test]
    fn a_bad_header_is_a_typed_error_that_never_shows_the_value() {
        let bad_name = BTreeMap::from([("a b".to_owned(), "c".to_owned())]);
        let err = Headers::try_from(bad_name).unwrap_err();
        assert!(matches!(&err, HeaderError::Name { name, .. } if name == "a b"), "{err:?}");
        assert!(std::error::Error::source(&err).is_some());
        let bad_value = BTreeMap::from([("x-token".to_owned(), "s3cret\n".to_owned())]);
        let err = Headers::try_from(bad_value).unwrap_err();
        assert!(matches!(&err, HeaderError::Value { name, .. } if name == "x-token"), "{err:?}");
        assert!(!err.to_string().contains("s3cret"), "{err}");
    }

    #[test]
    fn config_fields_parse_and_are_checked() {
        let hook = receiver("http://h", "");
        assert_eq!((hook.timeout(), hook.retries.get()), (DEFAULT_TIMEOUT, 2));
        assert!(hook.headers.map().is_empty());
        let hook = receiver("http://h", ", timeout = \"3s\", retries = 5, headers = { a = \"b\" }");
        assert_eq!((hook.timeout(), hook.retries.get()), (Duration::from_secs(3), 5));
        assert_eq!(format!("{:?}", hook.headers), r#"{"a"}"#);
        let auth = BasicAuth::new("u", Secret::new("p"));
        assert_eq!(format!("{auth:?}"), r#"BasicAuth { username: "u", password: <redacted> }"#);
        for (extra, needle) in [
            (", retries = 6", "maximum 5"),
            (", timeout = \"0s\"", "greater than zero"),
            (", headers = { \"a b\" = \"c\" }", "invalid header name \"a b\""),
            (", headers = { a = \"line\\nbreak\" }", "invalid value for header \"a\""),
            (", basic_auth = { username = \"u\" }", "missing field `password`"),
        ] {
            let toml =
                format!("[[receiver]]\nname = \"h\"\nwebhook = {{ url = \"http://h\"{extra} }}");
            let err = parse(&toml).unwrap_err();
            assert!(err.contains(needle), "{extra}: {err}");
        }
    }
}
