//! Alertmanager-style alerting: routes, receivers, grouping and templates.
//!
//! A [`Transition`](valycheck_core::Transition) from the health state machine
//! becomes an [`Alert`] (see [`on_transition`]): firing on a transition to
//! down, resolved on one from down. A [`RouteTree`] matches an alert's labels
//! to pick the [`Receiver`]s it goes to, with the grouping and timing each
//! route asks for. [`Alerting`] is the validated `[[receiver]]` and
//! `[[route]]` configuration as a whole. The [`Dispatcher`] groups alerts
//! per route, times their notifications and hands them to a [`Notifier`],
//! storing alerts and every send so a restart does not notify again.
//! Receivers render notifications with minijinja [`Template`]s over a
//! [`Context`] shaped like Alertmanager's. [`WebhookNotifier`] and
//! [`AlertmanagerNotifier`] send to one webhook or Alertmanager receiver
//! each. [`EmailNotifier`] sends the email receivers' notifications through
//! one [`Mailer`], built from the `[smtp]` table ([`Smtp`]). Maintenance
//! [`Windows`] mute the firing alerts they cover.
#![forbid(unsafe_code)]

mod alert;
mod alertmanager;
mod dispatch;
mod email;
mod error;
mod group;
mod http;
mod maintenance;
mod receiver;
mod route;
mod secret;
mod template;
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
pub use receiver::{
    AlertmanagerReceiver, EmailReceiver, HttpUrl, HttpUrlError, NamedReceiver, Receiver,
    WebhookReceiver,
};
pub use route::{
    AlertingError, LabelNameError, MatchOp, Matcher, MatcherError, Route, RouteDef, RouteTree,
    Timing,
};
pub use secret::Secret;
pub use template::{
    Context, DEFAULT_EMAIL_BODY, DEFAULT_EMAIL_HTML, DEFAULT_EMAIL_SUBJECT, EmailMessage, Template,
    TemplateError,
};
pub use webhook::{BasicAuth, HeaderError, Headers, WebhookNotifier};

/// The alerting configuration: receivers by name and the routes to them.
///
/// Built by [`Alerting::new`], which checks the rules that span tables: unique
/// receiver names, and every route reaching a receiver that exists. Empty by
/// default: alerts then show in the web UI only.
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
    /// [`AlertingError::DuplicateReceiver`] when two receivers share a
    /// name, or the error of [`RouteTree::new`].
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
