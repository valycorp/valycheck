//! Alertmanager-style alerting: routes, receivers, grouping and templates.
#![forbid(unsafe_code)]

mod alert;
mod alertmanager;
mod dispatch;
mod email;
mod error;
mod group;
mod http;
mod maintenance;
mod matcher;
mod receiver;
mod route;
mod secret;
mod template;
#[cfg(any(test, feature = "test-util"))]
pub mod test_log;
#[cfg(test)]
mod test_support;
mod webhook;

use std::collections::{BTreeMap, BTreeSet};

pub use alert::{
    ALERTNAME_DOWN, Alert, AlertState, Annotations, Change, Fingerprint, alert_labels,
    on_transition,
};
pub use alertmanager::AlertmanagerNotifier;
pub use dispatch::{AlertStore, Clock, DispatchHandle, Dispatcher, Notifier, Stopped};
pub use email::{
    DEFAULT_SMTP_TIMEOUT, EmailNotifier, Mailer, MailerError, Password, Smtp, SmtpAuth, SmtpTls,
};
pub use error::SendError;
pub use group::{GroupKey, Notification, SendLog, TEST_ALERTNAME, TEST_GROUP_KEY, needs_update};
pub use http::{Retries, TooManyRetries};
pub use maintenance::{Recurrence, Schedule, Window, WindowError, Windows};
pub use matcher::{LabelNameError, MatchOp, Matcher, MatcherError};
pub use receiver::{
    AlertmanagerReceiver, EmailReceiver, HttpUrl, HttpUrlError, NamedReceiver, Receiver,
    WebhookReceiver,
};
pub use route::{AlertingError, Route, RouteDef, RouteTree, Timing};
pub use secret::Secret;
pub use template::{
    Context, DEFAULT_EMAIL_BODY, DEFAULT_EMAIL_HTML, DEFAULT_EMAIL_SUBJECT, EmailMessage, Template,
    TemplateError,
};
pub use webhook::{BasicAuth, HeaderError, Headers, WebhookNotifier};

/// The alerting configuration: receivers by name and the routes to them.
///
/// Empty by default: alerts then show in the web UI only.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Alerting {
    receivers: BTreeMap<String, Receiver>,
    routes: RouteTree,
}

impl Alerting {
    /// Validates `receivers` and `routes` (in file order) together.
    ///
    /// # Errors
    ///
    /// The first rule broken: a duplicate receiver, a [`RouteTree::new`] error, or a slow repeat.
    pub fn new(
        receivers: Vec<NamedReceiver>,
        routes: Vec<RouteDef>,
    ) -> Result<Self, AlertingError> {
        let mut by_name = BTreeMap::new();
        for NamedReceiver { name, receiver } in receivers {
            if by_name.contains_key(&name) {
                return Err(AlertingError::DuplicateReceiver(name));
            }
            by_name.insert(name, receiver);
        }
        let names: BTreeSet<&str> = by_name.keys().map(String::as_str).collect();
        let routes = RouteTree::new(routes, &names)?;
        check_ends_after(routes.routes(), &by_name)?;
        Ok(Self { receivers: by_name, routes })
    }

    /// The receivers, by name.
    #[must_use]
    pub const fn receivers(&self) -> &BTreeMap<String, Receiver> {
        &self.receivers
    }

    /// The receiver called `name`.
    #[must_use]
    pub fn receiver(&self, name: &str) -> Option<&Receiver> {
        self.receivers.get(name)
    }

    /// The route tree.
    #[must_use]
    pub const fn routes(&self) -> &RouteTree {
        &self.routes
    }
}

/// Rejects a route whose `repeat` is not shorter than its Alertmanager receiver's
/// `ends_after`: Alertmanager would resolve the alert between repeats, then refire it.
fn check_ends_after(
    routes: &[Route],
    receivers: &BTreeMap<String, Receiver>,
) -> Result<(), AlertingError> {
    for route in routes {
        if let Some(Receiver::Alertmanager(alertmanager)) = receivers.get(route.receiver()) {
            let (repeat, ends_after) = (route.timing().repeat, alertmanager.ends_after());
            if repeat >= ends_after {
                return Err(AlertingError::RepeatNotBelowEndsAfter {
                    route: route.path().to_owned(),
                    receiver: route.receiver().to_owned(),
                    repeat,
                    ends_after,
                });
            }
        }
        check_ends_after(route.routes(), receivers)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    fn alerting(toml: &str) -> Result<Alerting, String> {
        #[derive(Deserialize)]
        struct File {
            receiver: Vec<NamedReceiver>,
            route: Vec<RouteDef>,
        }
        let file: File = toml::from_str(toml).map_err(|e| e.to_string())?;
        Alerting::new(file.receiver, file.route).map_err(|e| e.to_string())
    }

    fn am(extra: &str) -> String {
        format!(
            "[[receiver]]\nname = \"am\"\nalertmanager = {{ url = \"http://am:9093\"{extra} }}\n"
        )
    }

    #[test]
    fn a_route_repeats_an_alertmanager_receiver_faster_than_its_alerts_end() {
        alerting(&format!("{}[[route]]\nreceiver = \"am\"", am(""))).unwrap();
        alerting(&format!(
            "{}[[route]]\nreceiver = \"am\"\nrepeat = \"10m\"",
            am(", ends_after = \"30m\"")
        ))
        .unwrap();
        for (receiver, route, repeat, ends_after) in [
            ("", "repeat = \"5h\"", "18000s", "18000s"),
            ("", "repeat = \"24h\"", "86400s", "18000s"),
            (", ends_after = \"10m\"", "", "14400s", "600s"),
        ] {
            let err = alerting(&format!("{}[[route]]\nreceiver = \"am\"\n{route}", am(receiver)))
                .unwrap_err();
            let expected = format!(
                "route 1: repeat {repeat} is not shorter than the ends_after {ends_after} of \
                 Alertmanager receiver `am`"
            );
            assert!(err.contains(&expected), "{err}");
        }
    }

    #[test]
    fn a_child_route_is_checked_on_the_repeat_it_inherits_or_sets() {
        let child = |repeat: &str| {
            format!(
                "{}[[route]]\nreceiver = \"am\"\n  [[route.routes]]\n  match = {{ team = \"core\" }}\n{repeat}",
                am("")
            )
        };
        alerting(&child("")).unwrap();
        let err = alerting(&child("  repeat = \"6h\"")).unwrap_err();
        assert!(
            err.contains(
                "route 1.1: repeat 21600s is not shorter than the ends_after 18000s of \
                 Alertmanager receiver `am`"
            ),
            "{err}"
        );
        let slow_parent = format!(
            "{}[[route]]\nreceiver = \"am\"\nrepeat = \"6h\"\n  [[route.routes]]\n  match = {{ team = \"core\" }}",
            am("")
        );
        let err = alerting(&slow_parent).unwrap_err();
        assert!(err.contains("route 1: repeat 21600s"), "{err}");
    }

    #[test]
    fn only_an_alertmanager_receivers_routes_are_bounded_by_ends_after() {
        let hook = "[[receiver]]\nname = \"hook\"\nwebhook = { url = \"http://hook\" }\n\
                    [[receiver]]\nname = \"mail\"\nemail = { to = [\"ops@example.com\"] }\n";
        alerting(&format!(
            "{hook}[[route]]\nreceiver = \"hook\"\nrepeat = \"24h\"\n\
             [[route]]\nreceiver = \"mail\"\nrepeat = \"48h\""
        ))
        .unwrap();
    }
}
