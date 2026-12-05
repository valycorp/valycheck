//! Alerting in the running binary: the receivers behind one [`Notifier`],
//! the dispatcher fed from the scheduler's events, and both reloaded on
//! SIGHUP.
//!
//! [`Alerts::start`] builds a notifier for every receiver of the config
//! (reading the SMTP password once, when there is an `[smtp]` table) and
//! returns the dispatcher over the store for the caller to run.
//! [`Alerts::forward`] hands it each transition, resolves the open alert of
//! a monitor that starts paused or in maintenance, and resynchronizes the
//! open alerts with the stored health whenever it falls behind the
//! scheduler's events. [`Alerts::reload`] swaps in a reloaded config's
//! receivers and routes; the dispatcher regroups its alerts by the new
//! routes.
//!
//! The web follows alerting through two handles: the dispatcher stores
//! alerts through [`Announced`], which sends an [`AlertChanged`] after each
//! stored change, and [`Receivers`] is the receivers page's
//! [`TestSender`].

use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
};

use tokio::sync::{
    broadcast::{self, error::RecvError},
    watch,
};
use tokio_util::sync::CancellationToken;
use valycheck_core::{Event, Health, MonitorId, Transition};
use valycheck_notify::{
    Alert, AlertStore, Alerting, AlertmanagerNotifier, Clock, DispatchHandle, Dispatcher,
    EmailNotifier, Fingerprint, Mailer, Notification, Notifier, Receiver, SendError, SendLog, Smtp,
    Stopped, WebhookNotifier, Windows,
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
    async fn notify(&self, notification: &Notification) -> Result<(), SendError> {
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
    /// The receivers in force, replaced whole on a reload: a watch channel
    /// has no lock to poison.
    current: Arc<watch::Sender<Arc<Senders>>>,
    metrics: Metrics,
    /// What a test send is timed by.
    clock: Clock,
}

impl Receivers {
    fn new(senders: Senders, metrics: Metrics, clock: Clock) -> Self {
        Self { current: Arc::new(watch::Sender::new(Arc::new(senders))), metrics, clock }
    }

    fn current(&self) -> Arc<Senders> {
        Arc::clone(&self.current.borrow())
    }

    /// Swaps in `senders`, keeping the old receivers that `senders` does
    /// not name: until the dispatcher has the new routes, a group may still
    /// flush to one of them.
    fn replace(&self, mut senders: Senders) {
        self.current.send_modify(|current| {
            for (name, sender) in current.iter() {
                senders.entry(name.clone()).or_insert_with(|| sender.clone());
            }
            *current = Arc::new(senders);
        });
    }
}

impl Notifier for Receivers {
    async fn notify(&self, notification: &Notification) -> Result<(), SendError> {
        let senders = self.current();
        let name = &notification.receiver;
        let result = match senders.get(name) {
            Some(sender) => sender.notify(notification).await,
            None => Err(SendError::UnknownReceiver(name.clone())),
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
        Box::pin(async move {
            let notification = Notification::test(receiver, self.clock.now());
            self.notify(&notification).await.map_err(Into::into)
        })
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

/// What alerting runs over, as [`Alerts::start`] takes it.
pub struct Wiring {
    /// Where alerts and sends are stored.
    pub store: Store,
    /// Where sends and missed events are counted.
    pub metrics: Metrics,
    /// What alerts are timed by.
    pub clock: Clock,
    /// The maintenance windows, whose alerts are muted.
    pub maintenance: watch::Receiver<Windows>,
    /// Stops the dispatcher.
    pub shutdown: CancellationToken,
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
    /// What resolves are timed by.
    clock: Clock,
}

impl Alerts {
    /// Builds the receivers of `file`, links in notifications starting with
    /// `base_url`, and the dispatcher over `wiring`'s store, muting the
    /// alerts its maintenance windows cover, until its shutdown. Returns
    /// the dispatcher too, for the caller to run.
    ///
    /// # Errors
    ///
    /// When the mailer cannot be built: the SMTP password's environment
    /// variable is not set, or TLS cannot be set up.
    pub fn start(
        file: &FileConfig,
        base_url: &str,
        wiring: Wiring,
    ) -> Result<(Self, impl Future<Output = ()> + Send + 'static), String> {
        let Wiring { store, metrics, clock, maintenance, shutdown } = wiring;
        let mailer = file.smtp.as_ref().map(Mailer::new).transpose().map_err(|e| e.to_string())?;
        let senders = senders(&file.alerting, mailer.as_ref(), base_url)?;
        let receivers = Receivers::new(senders, metrics, clock);
        let routes = file.alerting.routes().clone();
        let (changes, _) = broadcast::channel(CHANGES_CAPACITY);
        let store = Announced { store, changes: changes.clone() };
        let (dispatcher, dispatch) =
            Dispatcher::new(routes, store, receivers.clone(), clock, shutdown);
        let dispatcher = dispatcher.with_maintenance(maintenance).run();
        let applied = Applied { alerting: file.alerting.clone(), smtp: file.smtp.clone(), mailer };
        let base_url = base_url.to_owned();
        Ok((Self { dispatch, receivers, changes, applied, base_url, clock }, dispatcher))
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
            if self.dispatch.resolve(&monitor, self.clock.now()).await.is_err() {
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
            file.smtp.as_ref().map(Mailer::new).transpose().map_err(|e| e.to_string())
        };
        let built = mailer.and_then(|mailer| {
            let senders = senders(&file.alerting, mailer.as_ref(), &self.base_url)?;
            Ok((mailer, senders))
        });
        let (mailer, senders) = match built {
            Ok(built) => built,
            Err(e) => {
                tracing::error!(error = %e, "receivers not reloaded, keeping the running ones");
                return;
            }
        };
        self.receivers.replace(senders);
        if self.dispatch.set_routes(file.alerting.routes().clone()).await.is_err() {
            tracing::warn!("the dispatcher has stopped; routes not reloaded");
            return;
        }
        self.applied = Applied { alerting: file.alerting.clone(), smtp: file.smtp.clone(), mailer };
        let receivers = file.alerting.receivers().len();
        tracing::info!(receivers, "reloaded the receivers and their routes");
    }
}

impl Alerts {
    /// Hands the scheduler's `events` to the dispatcher until `shutdown` or
    /// until it stops, reading each transition's monitor from `store`.
    pub fn forward(
        &self,
        events: broadcast::Receiver<Event>,
        store: Store,
        shutdown: CancellationToken,
    ) -> impl Future<Output = ()> + Send + 'static {
        let forwarder = Forwarder {
            store,
            dispatch: self.dispatch.clone(),
            metrics: self.receivers.metrics.clone(),
            clock: self.clock,
        };
        forwarder.run(events, shutdown)
    }
}

/// What hands the scheduler's events to the dispatcher.
struct Forwarder {
    store: Store,
    dispatch: DispatchHandle,
    /// Counts the events missed when it falls behind.
    metrics: Metrics,
    clock: Clock,
}

impl Forwarder {
    /// Hands each of `events` to the dispatcher until `shutdown` or until
    /// the dispatcher stops. Events missed by falling behind are counted and
    /// followed by a [`Self::resync`], since a lost transition would leave
    /// an alert unfired or unresolved.
    async fn run(self, mut events: broadcast::Receiver<Event>, shutdown: CancellationToken) {
        loop {
            let event = tokio::select! {
                () = shutdown.cancelled() => return,
                event = events.recv() => event,
            };
            let handed = match event {
                Ok(event) => self.hand(event).await,
                Err(RecvError::Lagged(missed)) => {
                    tracing::warn!(
                        missed,
                        "alerting fell behind and missed scheduler events; resynchronizing from the store"
                    );
                    self.metrics.record_missed_events(missed);
                    self.resync().await
                }
                Err(RecvError::Closed) => return,
            };
            if handed.is_err() {
                tracing::warn!("the dispatcher has stopped; alerts are no longer forwarded");
                return;
            }
        }
    }

    /// Each transition with its monitor as stored, and a monitor that
    /// starts paused or in maintenance (it was paused, or left the config)
    /// as a resolve of its open alert, as neither emits a transition.
    async fn hand(&self, event: Event) -> Result<(), Stopped> {
        match event {
            Event::Transition { monitor, transition } => match self.store.monitor(&monitor).await {
                Ok(Some(monitor)) => self.dispatch.transition(&monitor, transition).await,
                // Deleted meanwhile: its alerts went with it.
                Ok(None) => Ok(()),
                Err(e) => {
                    tracing::error!(monitor = %monitor, error = %e, "transition not alerted");
                    Ok(())
                }
            },
            Event::State { monitor, health: Health::Paused | Health::Maintenance } => {
                self.dispatch.resolve(&monitor, self.clock.now()).await
            }
            _ => Ok(()),
        }
    }

    /// Brings the open alerts in line with the stored health, the source
    /// of truth: a monitor stored down without an open alert fires one,
    /// from now, and one with an open alert that is no longer down has it
    /// resolved. The dispatcher ignores a fire for a monitor already firing
    /// and a resolve with nothing open, so a transition still on its way
    /// changes nothing twice.
    async fn resync(&self) -> Result<(), Stopped> {
        let (monitors, open) =
            match (self.store.monitors().await, AlertStore::open_alerts(&self.store).await) {
                (Ok(monitors), Ok(open)) => (monitors, open),
                (Err(e), _) | (_, Err(e)) => {
                    tracing::error!(error = %e, "alerting not resynchronized");
                    return Ok(());
                }
            };
        let open: HashSet<MonitorId> = open.into_iter().map(|(id, _)| id).collect();
        for monitor in monitors {
            let down = match self.store.state(&monitor.id).await {
                Ok(health) => health == Some(Health::Down),
                Err(e) => {
                    tracing::error!(monitor = %monitor.id, error = %e, "alert not resynchronized");
                    continue;
                }
            };
            match (down, open.contains(&monitor.id)) {
                (true, false) => {
                    let at = self.clock.now();
                    let down = Transition { from: Health::Up, to: Health::Down, at };
                    self.dispatch.transition(&monitor, down).await?;
                }
                (false, true) => self.dispatch.resolve(&monitor.id, self.clock.now()).await?,
                _ => {}
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use jiff::Timestamp;
    use valycheck_core::{Beat, Check, Labels, Monitor, Outcome, Source, TcpCheck, Verdict};
    use valycheck_notify::RouteTree;

    use super::*;

    /// A stored TCP monitor called `api`.
    async fn api(store: &Store) -> Monitor {
        let monitor = Monitor::new(valycheck_core::MonitorParts {
            id: MonitorId::new("api"),
            name: "api".to_owned(),
            interval: "1h".parse().unwrap(),
            retries: 0,
            labels: Labels::new(),
            source: Source::File,
            badges: false,
            check: Check::Tcp(TcpCheck { host: "127.0.0.1".to_owned(), port: 9 }),
        })
        .unwrap();
        store.insert_monitor(&monitor).await.unwrap();
        monitor
    }

    #[tokio::test]
    async fn each_stored_alert_change_is_announced_after_it_is_stored() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("valycheck.db")).await.unwrap();
        let monitor = api(&store).await;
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

    /// Sends nothing anywhere.
    struct Quiet;

    #[allow(clippy::unused_async_trait_impl, reason = "the trait's future, ready at once")]
    impl Notifier for Quiet {
        async fn notify(&self, _: &Notification) -> Result<(), SendError> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn a_down_transition_lost_to_lag_still_fires_its_alert() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("valycheck.db")).await.unwrap();
        let monitor = api(&store).await;
        let id = monitor.id.clone();
        // Stored down, as the scheduler stores a beat before publishing it.
        let verdict = Verdict::Down { reason: "refused".to_owned() };
        let outcome = Outcome { verdict, latency: None, cert_expires_at: None };
        let beat =
            Beat { monitor: id.clone(), at: Timestamp::now(), outcome, health: Health::Down };
        store.append_beat(&beat).await.unwrap();

        // The transition, then enough events to push it out of the channel
        // before the forwarder reads anything.
        let (events, behind) = broadcast::channel(2);
        let down = Transition { from: Health::Up, to: Health::Down, at: Timestamp::now() };
        events.send(Event::Transition { monitor: id.clone(), transition: down }).unwrap();
        for _ in 0..4 {
            events.send(Event::State { monitor: id.clone(), health: Health::Down }).unwrap();
        }

        let shutdown = CancellationToken::new();
        let clock = Clock::system();
        let (dispatcher, dispatch) =
            Dispatcher::new(RouteTree::default(), store.clone(), Quiet, clock, shutdown.clone());
        let dispatcher = tokio::spawn(dispatcher.run());
        let metrics = Metrics::default();
        let forwarder =
            Forwarder { store: store.clone(), dispatch, metrics: metrics.clone(), clock };
        let forwarding = tokio::spawn(forwarder.run(behind, shutdown.clone()));

        let open = async || AlertStore::open_alerts(&store).await.unwrap();
        let fired = async {
            loop {
                let open = open().await;
                if !open.is_empty() {
                    return open;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        let fired = tokio::time::timeout(Duration::from_secs(10), fired).await.unwrap();
        assert_eq!(fired.iter().map(|(m, _)| m).collect::<Vec<_>>(), [&id]);
        let text = metrics.encode().unwrap();
        assert!(text.lines().any(|l| l == "valycheck_alerting_missed_events_total 3"), "{text}");

        shutdown.cancel();
        forwarding.await.unwrap();
        dispatcher.await.unwrap();
        store.close().await;
    }

    /// A config with a webhook receiver for each of `names`.
    fn webhooks(names: &[&str]) -> FileConfig {
        let receivers: Vec<String> = names
            .iter()
            .map(|n| format!("[[receiver]]\nname = \"{n}\"\nwebhook = {{ url = \"https://h\" }}\n"))
            .collect();
        FileConfig::parse(&receivers.concat()).unwrap()
    }

    #[tokio::test]
    async fn a_reload_keeps_the_dropped_receivers_and_sends_count_by_receiver() {
        let metrics = Metrics::default();
        let built = |names: &[&str]| senders(&webhooks(names).alerting, None, "").unwrap();
        let receivers = Receivers::new(built(&["a"]), metrics.clone(), Clock::system());
        let shared = receivers.clone();

        receivers.replace(built(&["b"]));
        // Clones share the swap, and the dropped receiver stays.
        assert_eq!(shared.current().keys().collect::<Vec<_>>(), ["a", "b"]);

        let unknown = Notification::test("c", Timestamp::now());
        let err = shared.notify(&unknown).await.unwrap_err();
        assert_eq!(err.to_string(), "no receiver is called `c`");
        let text = metrics.encode().unwrap();
        let line = "valycheck_notifications_total{receiver=\"c\",result=\"failure\"} 1";
        assert!(text.lines().any(|l| l == line), "{text}");
    }
}
