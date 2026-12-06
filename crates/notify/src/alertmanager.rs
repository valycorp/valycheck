//! The Alertmanager receiver: alerts posted to an external Alertmanager's
//! `/api/v2/alerts`, which then routes, groups and notifies on its own.
//!
//! Each alert goes as Alertmanager's `postableAlert`: `labels`,
//! `annotations`, `startsAt`, `endsAt` and `generatorURL`. A resolved
//! alert ends when it resolved. A firing one ends `ends_after` past the
//! send, as Prometheus does with its own alerts: every repeat pushes the end
//! further, and an alert valycheck stops sending (because it stopped, say)
//! resolves in Alertmanager by itself instead of firing forever.

use std::time::Duration;

use jiff::Timestamp;
use reqwest::header::CONTENT_TYPE;
use serde::Serialize;
use valycheck_core::{Interval, Labels};

use crate::group::later;
use crate::http::{self, BACKOFF, DEFAULT_TIMEOUT};
use crate::{Alert, AlertmanagerReceiver, Annotations, Clock, Notification, Notifier, SendError};

/// How long a firing alert lasts past a send when the receiver sets no
/// `ends_after`: the default `repeat` (4h) plus a margin of more than
/// one default `group_interval` (5m), so a repeat lands before it.
const DEFAULT_ENDS_AFTER: Duration = Duration::from_hours(5);

/// One alert as Alertmanager's API takes it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PostableAlert<'a> {
    labels: &'a Labels,
    annotations: &'a Annotations,
    starts_at: String,
    ends_at: String,
    #[serde(rename = "generatorURL", skip_serializing_if = "str::is_empty")]
    generator_url: &'a str,
}

impl AlertmanagerReceiver {
    /// How long one attempt may take.
    #[must_use]
    pub fn timeout(&self) -> Duration {
        self.timeout.map_or(DEFAULT_TIMEOUT, Interval::as_duration)
    }

    /// How long past a send a firing alert ends.
    #[must_use]
    pub fn ends_after(&self) -> Duration {
        self.ends_after.map_or(DEFAULT_ENDS_AFTER, Interval::as_duration)
    }

    /// Where alerts are posted: `{url}/api/v2/alerts`.
    #[must_use]
    pub fn endpoint(&self) -> String {
        format!("{}/api/v2/alerts", self.url.as_str().trim_end_matches('/'))
    }
}

/// The request body for `alerts` sent at `now`: a JSON array of
/// postable alerts. A firing alert ends `ends_after` past `now`, the time
/// its sender was given.
fn body(alerts: &[Alert], external_url: &str, now: Timestamp, ends_after: Duration) -> String {
    let alerts: Vec<PostableAlert<'_>> = alerts
        .iter()
        .map(|alert| PostableAlert {
            labels: alert.labels(),
            annotations: alert.annotations(),
            starts_at: alert.started_at().to_string(),
            ends_at: alert.ended_at().unwrap_or_else(|| later(now, ends_after)).to_string(),
            generator_url: external_url,
        })
        .collect();
    // Maps of strings and strings: serializing cannot fail.
    serde_json::to_string(&alerts).unwrap_or_default()
}

/// Sends notifications to one external Alertmanager.
#[derive(Debug, Clone)]
pub struct AlertmanagerNotifier {
    receiver: AlertmanagerReceiver,
    external_url: String,
    backoff: Duration,
    /// Read for the `endsAt` of a firing alert.
    clock: Clock,
}

impl AlertmanagerNotifier {
    /// A notifier posting to `receiver`, its alerts linking to
    /// `external_url` (`VALYCHECK_BASE_URL`; no `generatorURL` when empty)
    /// and reading `clock` for when a send is: hand it the dispatcher's
    /// clock, so the time a test injects there is the time on the wire.
    #[must_use]
    pub fn new(
        receiver: AlertmanagerReceiver,
        external_url: impl Into<String>,
        clock: Clock,
    ) -> Self {
        Self { receiver, external_url: external_url.into(), backoff: BACKOFF, clock }
    }
}

impl Notifier for AlertmanagerNotifier {
    /// Posts the notification's alerts; its grouping is Alertmanager's to
    /// redo.
    async fn notify(&self, notification: &Notification) -> Result<(), SendError> {
        let am = &self.receiver;
        let body =
            body(&notification.alerts, &self.external_url, self.clock.now(), am.ends_after());
        let endpoint = am.endpoint();
        let request = |client: &reqwest::Client| {
            client
                .post(&endpoint)
                .header(CONTENT_TYPE, "application/json")
                .timeout(am.timeout())
                .body(body.clone())
        };
        http::post(request, am.retries, self.backoff).await
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::http::fixture;
    use crate::test_support::{at, parse};
    use crate::{GroupKey, Receiver};

    fn alert(monitor: &str, ended: Option<Timestamp>) -> Alert {
        let labels = Labels::from([
            ("alertname".into(), "MonitorDown".into()),
            ("monitor".into(), monitor.into()),
            ("kind".into(), "tcp".into()),
        ]);
        let summary = Annotations::from([("summary".into(), format!("{monitor} is down"))]);
        Alert::restore(labels, summary, at(0), ended)
    }

    fn notification() -> Notification {
        Notification {
            receiver: "am".into(),
            group_key: GroupKey::from_stored(r#"1:{alertname="MonitorDown"}"#.into()),
            group_labels: Labels::from([("alertname".into(), "MonitorDown".into())]),
            alerts: vec![alert("api", None), alert("db", Some(at(300)))],
        }
    }

    fn receiver(url: &str, extra: &str) -> Result<AlertmanagerReceiver, String> {
        let toml =
            format!("[[receiver]]\nname = \"am\"\nalertmanager = {{ url = \"{url}\"{extra} }}");
        match parse(&toml)? {
            Receiver::Alertmanager(am) => Ok(am),
            other => Err(format!("not an alertmanager receiver: {other:?}")),
        }
    }

    /// A notifier sending to `am` from 08:10 by the injected clock.
    fn notifier(am: AlertmanagerReceiver, external_url: &str) -> (AlertmanagerNotifier, Clock) {
        let clock = Clock::starting_at(at(600));
        let notifier = AlertmanagerNotifier {
            backoff: Duration::from_millis(1),
            ..AlertmanagerNotifier::new(am, external_url, clock)
        };
        (notifier, clock)
    }

    /// Sends [`notification`] with `am` and returns the request and what it
    /// posted, the `endsAt` of its first alert taken out, after checking that the time
    /// is `ends_after` past a reading of `clock` from around the send: the
    /// clock the notifier was given, 2027-01-15, not the wall clock's.
    async fn posted(
        server: &fixture::Fixture,
        am: &AlertmanagerNotifier,
        clock: Clock,
        ends_after: Duration,
    ) -> (fixture::Recorded, serde_json::Value) {
        let before = clock.now();
        am.notify(&notification()).await.unwrap();
        let after = clock.now();
        let [request] = server.requests().try_into().unwrap();
        let mut json = request.json();
        let ends_at = json[0].as_object_mut().unwrap().remove("endsAt").unwrap();
        let ends_at: Timestamp =
            ends_at.as_str().expect("a firing alert's endsAt").parse().unwrap();
        assert!(
            later(before, ends_after) <= ends_at && ends_at <= later(after, ends_after),
            "{ends_at}"
        );
        (request, json)
    }

    #[tokio::test]
    async fn posts_the_alerts_to_the_v2_api() {
        let server = fixture::serve(&[]).await;
        let (am, clock) =
            notifier(receiver(&server.url("/am/"), "").unwrap(), "https://up.example.com");
        // Sent at 08:10, a firing alert ending 5h later unless sent again.
        let (request, json) = posted(&server, &am, clock, DEFAULT_ENDS_AFTER).await;
        assert_eq!(request.path, "/am/api/v2/alerts");
        assert_eq!(request.header("content-type"), "application/json");
        let labels = |monitor: &str| json!({ "alertname": "MonitorDown", "kind": "tcp", "monitor": monitor });
        assert_eq!(
            json,
            json!([
                {
                    "labels": labels("api"),
                    "annotations": { "summary": "api is down" },
                    "startsAt": "2027-01-15T08:00:00Z",
                    "generatorURL": "https://up.example.com",
                },
                {
                    "labels": labels("db"),
                    "annotations": { "summary": "db is down" },
                    "startsAt": "2027-01-15T08:00:00Z",
                    "endsAt": "2027-01-15T08:05:00Z",
                    "generatorURL": "https://up.example.com",
                },
            ])
        );
    }

    #[tokio::test]
    async fn ends_after_sets_a_firing_alerts_end_and_no_base_url_no_generator_url() {
        let server = fixture::serve(&[]).await;
        let (am, clock) =
            notifier(receiver(&server.url(""), ", ends_after = \"10m\"").unwrap(), "");
        // Sent at 08:10 by the clock it was given, ending ten minutes later.
        let (request, json) = posted(&server, &am, clock, Duration::from_mins(10)).await;
        assert_eq!(request.path, "/api/v2/alerts");
        assert_eq!(json[0].get("generatorURL"), None);
    }

    #[tokio::test]
    async fn a_non_2xx_answer_is_a_failed_send() {
        let server = fixture::serve(&[400]).await;
        let (am, _) = notifier(receiver(&server.url(""), "").unwrap(), "");
        let err = am.notify(&notification()).await.unwrap_err();
        assert_eq!(err.to_string(), "HTTP 400 Bad Request: answered 400");
        assert!(!err.is_transient());
        let server = fixture::serve(&[500, 500]).await;
        let (am, _) = notifier(receiver(&server.url(""), ", retries = 1").unwrap(), "");
        let err = am.notify(&notification()).await.unwrap_err();
        assert_eq!(
            err.to_string(),
            "HTTP 500 Internal Server Error: answered 500 (after 2 attempts)"
        );
    }

    #[test]
    fn config_defaults_and_errors() {
        let am = receiver("http://am:9093", "").unwrap();
        assert_eq!(am.endpoint(), "http://am:9093/api/v2/alerts");
        let am = receiver("http://am:9093/prefix/", "").unwrap();
        assert_eq!(am.endpoint(), "http://am:9093/prefix/api/v2/alerts");
        for url in ["http://am:9093/?token=s3cret", "http://am:9093#s3cret", "http://am/x?a=1#b"] {
            let err = receiver(url, "").unwrap_err();
            assert!(err.contains("without a query or fragment"), "{url}: {err}");
            // toml quotes the offending line; the message itself does not.
            let message = err.lines().last().unwrap_or_default();
            assert!(!message.contains("s3cret"), "{err}");
        }
        assert_eq!(
            (am.timeout(), am.ends_after(), am.retries.get()),
            (DEFAULT_TIMEOUT, DEFAULT_ENDS_AFTER, 2)
        );
        let am =
            receiver("http://am", ", timeout = \"2s\", retries = 0, ends_after = \"1h\"").unwrap();
        assert_eq!(
            (am.timeout(), am.ends_after(), am.retries.get()),
            (Duration::from_secs(2), Duration::from_hours(1), 0)
        );
        let err = receiver("http://am", ", headers = { a = \"b\" }").unwrap_err();
        assert!(err.contains("unknown field `headers`"), "{err}");
    }
}
