//! Alerting in the running binary: the receivers behind one [`Notifier`],
//! the dispatcher fed from the scheduler's events, and both reloaded on
//! SIGHUP.
//!
//! [`Alerts::start`] builds a notifier for every receiver of the config
//! (reading the SMTP password once, when there is an `[smtp]` table) and
//! spawns the dispatcher over the store. [`forward`] hands it each
//! transition, and resolves the open alert of a monitor that starts paused
//! or in maintenance. [`Alerts::reload`] swaps in a reloaded config's
//! receivers and routes; the dispatcher regroups its alerts by the new
//! routes.
//!
//! The web follows alerting through two handles: the dispatcher stores
//! alerts through [`Announced`], which sends an [`AlertChanged`] after each
//! stored change, and [`Receivers`] is the receivers page's
//! [`TestSender`].

use std::{
    collections::BTreeMap,
    sync::{Arc, PoisonError, RwLock},
};

use jiff::Timestamp;
use tokio::{
    sync::{
        broadcast::{self, error::RecvError},
        watch,
    },
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;
use valycheck_core::{Event, Health, MonitorId};
use valycheck_notify::{
    Alert, AlertStore, Alerting, AlertmanagerNotifier, Clock, DispatchHandle, Dispatcher,
    EmailNotifier, Fingerprint, Mailer, Notification, Notifier, Receiver, SendLog, Smtp,
    WebhookNotifier, Windows,
};
use valycheck_store::Store;
use valycheck_web::{AlertChanged, AppState, Metrics, TestFuture, TestSender};

use crate::config::FileConfig;

/// How many alert changes may wait for a slow alerts page; one that falls
/// further behind re-reads the store anyway.
const CHANGES_CAPACITY: usize = 64;

/// One receiver's notifier.
#[derive(Debug, Clone)]
enum Sender {
    /// Every email receiver shares one notifier and its mailer.
    Email(Arc<EmailNotifier>),
    Webhook(WebhookNotifier),
    Alertmanager(AlertmanagerNotifier),
}

impl Sender {
    async fn notify(&self, notification: &Notification) -> Result<(), String> {
        match self {
            Self::Email(email) => email.notify(notification).await,
            Self::Webhook(hook) => hook.notify(notification).await,
            Self::Alertmanager(manager) => manager.notify(notification).await,
        }
    }
}

/// The notifiers of a config's receivers, by receiver name.
type Senders = BTreeMap<String, Sender>;

/// A notifier for every receiver of `alerting`, the email ones sending
/// through `mailer`, with `base_url` for links.
fn senders(
    alerting: &Alerting,
    mailer: Option<&Mailer>,
    base_url: &str,
) -> Result<Senders, String> {
    let email = mailer.map(|m| Arc::new(EmailNotifier::new(m.clone(), alerting, base_url)));
    let mut senders = Senders::new();
    for (name, receiver) in alerting.receivers() {
        let sender = match receiver {
            Receiver::Email(_) => Sender::Email(email.clone().ok_or_else(|| {
                format!("receiver `{name}` sends email, which needs an [smtp] table: there is none")
            })?),
            Receiver::Webhook(hook) => {
                Sender::Webhook(WebhookNotifier::new(hook.clone(), base_url))
            }
            Receiver::Alertmanager(manager) => {
                Sender::Alertmanager(AlertmanagerNotifier::new(manager.clone(), base_url))
            }
        };
        senders.insert(name.clone(), sender);
    }
    Ok(senders)
}

/// The dispatcher's [`Notifier`]: sends each notification with the
/// notifier of the receiver it names, and counts it in
/// `valycheck_notifications_total`. Clones share the receivers, which a
/// reload swaps.
#[derive(Debug, Clone)]
pub struct Receivers {
    current: Arc<RwLock<Arc<Senders>>>,
    metrics: Metrics,
}

impl Receivers {
    fn new(senders: Senders, metrics: Metrics) -> Self {
        Self { current: Arc::new(RwLock::new(Arc::new(senders))), metrics }
    }

    fn current(&self) -> Arc<Senders> {
        // A swap is a single assignment, so a poisoned lock still holds a
        // whole value.
        Arc::clone(&self.current.read().unwrap_or_else(PoisonError::into_inner))
    }

    /// Swaps in `senders`, keeping the old receivers that `senders` does
    /// not name: until the dispatcher has the new routes, a group may still
    /// flush to one of them.
    fn replace(&self, mut senders: Senders) {
        for (name, sender) in self.current().iter() {
            senders.entry(name.clone()).or_insert_with(|| sender.clone());
        }
        *self.current.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(senders);
    }
}

impl Notifier for Receivers {
    async fn notify(&self, notification: &Notification) -> Result<(), String> {
        let senders = self.current();
        let name = &notification.receiver;
        let result = match senders.get(name) {
            Some(sender) => sender.notify(notification).await,
            None => Err(format!("no receiver is called `{name}`")),
        };
        self.metrics.record_notification(name, result.is_ok());
        result
    }
}

/// A test send goes through the receiver's own notifier and counts in
/// `valycheck_notifications_total` like any send. The web logs it in the
/// receiver's send history and warns when it fails, so nothing is logged
/// here.
impl TestSender for Receivers {
    fn send_test<'a>(&'a self, receiver: &'a str) -> TestFuture<'a> {
        Box::pin(async move { self.notify(&Notification::test(receiver, Timestamp::now())).await })
    }
}

/// The dispatcher's [`AlertStore`]: the store, sending an [`AlertChanged`]
/// to `changes` after each alert it stores, so the alerts page follows.
#[derive(Debug, Clone)]
struct Announced {
    store: Store,
    changes: broadcast::Sender<AlertChanged>,
}

impl AlertStore for Announced {
    async fn save_alert(&self, monitor: &MonitorId, alert: &Alert) -> valycheck_store::Result<()> {
        AlertStore::save_alert(&self.store, monitor, alert).await?;
        // No page open, nobody to tell.
        let _ = self.changes.send(AlertChanged { monitor: monitor.clone() });
        Ok(())
    }

    async fn open_alerts(&self) -> valycheck_store::Result<Vec<(MonitorId, Alert)>> {
        AlertStore::open_alerts(&self.store).await
    }

    async fn latest_alerts(
        &self,
        fingerprints: &[Fingerprint],
    ) -> valycheck_store::Result<Vec<(MonitorId, Alert)>> {
        AlertStore::latest_alerts(&self.store, fingerprints).await
    }

    async fn record_send(&self, send: &SendLog) -> valycheck_store::Result<()> {
        AlertStore::record_send(&self.store, send).await
    }

    async fn last_sends(&self) -> valycheck_store::Result<Vec<SendLog>> {
        AlertStore::last_sends(&self.store).await
    }
}

/// What the running receivers were built from.
struct Applied {
    alerting: Alerting,
    smtp: Option<Smtp>,
    mailer: Option<Mailer>,
}

/// The running alerting: the dispatcher's handle and the receivers it
/// sends through.
pub struct Alerts {
    dispatch: DispatchHandle,
    receivers: Receivers,
    /// Sent after each stored alert change.
    changes: broadcast::Sender<AlertChanged>,
    applied: Applied,
    base_url: String,
}

impl Alerts {
    /// Builds the receivers of `file`, links in notifications starting with
    /// `base_url`, and spawns the dispatcher over `store`, muting the alerts
    /// the windows in `maintenance` cover, until `shutdown`. Returns the
    /// dispatcher's task too.
    ///
    /// # Errors
    ///
    /// When the mailer cannot be built: the SMTP password's environment
    /// variable is not set, or TLS cannot be set up.
    #[allow(
        clippy::too_many_arguments,
        reason = "each is a separate handle the dispatcher and receivers are built over"
    )]
    pub fn start(
        file: &FileConfig,
        store: Store,
        metrics: Metrics,
        base_url: &str,
        maintenance: watch::Receiver<Windows>,
        shutdown: CancellationToken,
    ) -> Result<(Self, JoinHandle<()>), String> {
        let mailer = file.smtp.as_ref().map(Mailer::new).transpose()?;
        let receivers =
            Receivers::new(senders(&file.alerting, mailer.as_ref(), base_url)?, metrics);
        let routes = file.alerting.routes().clone();
        let (changes, _) = broadcast::channel(CHANGES_CAPACITY);
        let store = Announced { store, changes: changes.clone() };
        let (dispatcher, dispatch) =
            Dispatcher::new(routes, store, receivers.clone(), Clock::system(), shutdown);
        let task = tokio::spawn(dispatcher.with_maintenance(maintenance).run());
        let applied = Applied { alerting: file.alerting.clone(), smtp: file.smtp.clone(), mailer };
        let base_url = base_url.to_owned();
        Ok((Self { dispatch, receivers, changes, applied, base_url }, task))
    }

    /// The dispatcher's handle.
    pub fn handle(&self) -> DispatchHandle {
        self.dispatch.clone()
    }

    /// `state` with the web's view of alerting: the stored alert changes
    /// for the alerts page, and the receivers, listed as they were at
    /// start, with test sends through the running ones.
    pub fn wire_web(&self, state: AppState) -> AppState {
        state
            .with_alert_events(self.changes.clone())
            .with_receivers(self.applied.alerting.receivers())
            .with_test_sender(Arc::new(self.receivers.clone()))
    }

    /// Resolves the open alerts of `monitors`, which left the config.
    pub async fn resolve_removed(&self, monitors: Vec<MonitorId>) {
        for monitor in monitors {
            if self.dispatch.resolve(&monitor, Timestamp::now()).await.is_err() {
                return;
            }
        }
    }

    /// Applies the receivers and routes of a reloaded `file`, when they
    /// changed. The mailer is rebuilt, reading the password again, only when
    /// the `[smtp]` table changed. When the new receivers cannot be built
    /// the running ones stay, routes included, and the error is logged.
    pub async fn reload(&mut self, file: &FileConfig) {
        if file.alerting == self.applied.alerting && file.smtp == self.applied.smtp {
            return;
        }
        let mailer = if file.smtp == self.applied.smtp {
            Ok(self.applied.mailer.clone())
        } else {
            file.smtp.as_ref().map(Mailer::new).transpose()
        };
        let built = mailer.and_then(|mailer| {
            let senders = senders(&file.alerting, mailer.as_ref(), &self.base_url)?;
            Ok((mailer, senders))
        });
        let (mailer, senders) = match built {
            Ok(built) => built,
            Err(e) => {
                tracing::error!("receivers not reloaded, keeping the running ones: {e}");
                return;
            }
        };
        self.receivers.replace(senders);
        if self.dispatch.set_routes(file.alerting.routes().clone()).await.is_err() {
            tracing::warn!("the dispatcher has stopped; routes not reloaded");
            return;
        }
        self.applied = Applied { alerting: file.alerting.clone(), smtp: file.smtp.clone(), mailer };
        tracing::info!("reloaded {} receivers and their routes", file.alerting.receivers().len());
    }
}

/// Hands the scheduler's `events` to the dispatcher until `shutdown` or
/// until it stops: each transition with its monitor as stored, and a
/// monitor that starts paused or in maintenance (it was paused, or left the
/// config) as a resolve of its open alert, as neither emits a transition.
pub async fn forward(
    mut events: broadcast::Receiver<Event>,
    store: Store,
    dispatch: DispatchHandle,
    shutdown: CancellationToken,
) {
    loop {
        let event = tokio::select! {
            () = shutdown.cancelled() => return,
            event = events.recv() => event,
        };
        let handed = match event {
            Ok(Event::Transition { monitor, transition }) => match store.monitor(&monitor).await {
                Ok(Some(monitor)) => dispatch.transition(&monitor, transition).await,
                // Deleted meanwhile: its alerts went with it.
                Ok(None) => Ok(()),
                Err(e) => {
                    tracing::error!(monitor = %monitor, "transition not alerted: {e}");
                    Ok(())
                }
            },
            Ok(Event::State { monitor, health: Health::Paused | Health::Maintenance }) => {
                dispatch.resolve(&monitor, Timestamp::now()).await
            }
            Ok(_) => Ok(()),
            Err(RecvError::Lagged(missed)) => {
                tracing::warn!("alerting fell behind and missed {missed} scheduler events");
                Ok(())
            }
            Err(RecvError::Closed) => return,
        };
        if handed.is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use valycheck_core::{Check, Labels, Monitor, Source, TcpCheck};

    use super::*;

    #[tokio::test]
    async fn each_stored_alert_change_is_announced_after_it_is_stored() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("valycheck.db")).await.unwrap();
        let monitor = Monitor {
            id: MonitorId::new("api"),
            name: "api".to_owned(),
            interval: "1h".parse().unwrap(),
            retries: 0,
            labels: Labels::new(),
            source: Source::File,
            badges: false,
            check: Check::Tcp(TcpCheck { host: "127.0.0.1".to_owned(), port: 9 }),
        };
        store.insert_monitor(&monitor).await.unwrap();
        let (changes, mut announced) = broadcast::channel(4);
        let store = Announced { store, changes };

        let mut alert = Alert::firing(&monitor, Timestamp::now());
        store.save_alert(&monitor.id, &alert).await.unwrap();
        let changed = announced.try_recv().unwrap();
        assert_eq!(changed, AlertChanged { monitor: monitor.id.clone() });
        // Already stored when announced.
        assert_eq!(AlertStore::open_alerts(&store).await.unwrap().len(), 1);

        alert.resolve(Timestamp::now());
        store.save_alert(&monitor.id, &alert).await.unwrap();
        assert_eq!(announced.try_recv().unwrap(), changed);
        assert_eq!(AlertStore::open_alerts(&store).await.unwrap().len(), 0);

        // Nobody listening is no error.
        drop(announced);
        store.save_alert(&monitor.id, &alert).await.unwrap();
        store.store.close().await;
    }
}
