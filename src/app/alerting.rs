//! Alerting in the running binary: the receivers behind one [`Notifier`],
//! the dispatcher fed from the scheduler's events, and both reloaded on
//! SIGHUP.
//!
//! [`Alerts::start`] builds a notifier for every receiver of the config
//! (reading the SMTP password once, when there is an `[smtp]` table) and
//! returns the dispatcher over the store for the caller to run.
//! [`Alerts::forward`] hands it each transition, resolves the open alert of
//! a monitor that starts paused or in maintenance, and of a removed one
//! given to its [`Resolver`] after the transitions it published, and
//! resynchronizes the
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
    time::Duration,
};

use tokio::sync::{
    broadcast::{
        self,
        error::{RecvError, TryRecvError},
    },
    mpsc, oneshot, watch,
};
use tokio_util::sync::CancellationToken;
use valycheck_core::{Event, Health, Monitor, MonitorId, Transition};
use valycheck_notify::{
    Alert, AlertStore, Alerting, AlertmanagerNotifier, Clock, DispatchHandle, Dispatcher,
    EmailNotifier, Fingerprint, Mailer, Notification, Notifier, Receiver, SendError, SendLog, Smtp,
    Stopped, WebhookNotifier, Windows,
};
use valycheck_store::Store;
use valycheck_web::{AlertChanged, AppState, Metrics, TestFuture, TestSender};

use crate::{config::FileConfig, scheduler::Repo};

/// How many alert changes may wait for a slow alerts page; one that falls
/// further behind re-reads the store anyway.
const CHANGES_CAPACITY: usize = 64;

/// How many times the forwarder reads the monitor of a transition while the
/// store cannot read it, in all. Once they are used up the transition counts
/// as missed, and the open alerts are resynchronized from the store instead.
const READ_ATTEMPTS: usize = 3;
/// How long the forwarder waits before reading the monitor of a transition,
/// or a resync's store, again, doubling with each failure up to
/// [`READ_MAX_BACKOFF`]. Short next to a store that is away for a moment,
/// after which the read succeeds; the resync that follows a last failure
/// corrects the rest.
const READ_BACKOFF: Duration = Duration::from_millis(250);
const READ_MAX_BACKOFF: Duration = Duration::from_secs(2);

/// How many removed monitors may wait for the forwarder to resolve their
/// alerts: one per delete or reload in flight, so a handful.
const REMOVALS_CAPACITY: usize = 16;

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
/// through `mailer`, with `base_url` for links and `clock` for what they
/// put on the wire as the time of a send.
fn senders(
    alerting: &Alerting,
    mailer: Option<&Mailer>,
    base_url: &str,
    clock: Clock,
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
                Sender::Alertmanager(AlertmanagerNotifier::new(manager.clone(), base_url, clock))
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
    /// flush to one of them. [`Receivers::retain`] drops them once it has.
    fn replace(&self, mut senders: Senders) {
        self.current.send_modify(|current| {
            for (name, sender) in current.iter() {
                senders.entry(name.clone()).or_insert_with(|| sender.clone());
            }
            *current = Arc::new(senders);
        });
    }

    /// Drops every receiver `configured` does not name: once the
    /// dispatcher routes by the config that names them, no group flushes to
    /// any other. A send the dispatcher started by the old routes but whose
    /// task had not yet looked its receiver up then fails as an unknown
    /// receiver, one the operator has removed.
    fn retain(&self, configured: &BTreeMap<String, Receiver>) {
        self.current.send_modify(|current| {
            let mut senders = Senders::clone(current);
            senders.retain(|name, _| configured.contains_key(name));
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

/// A removed monitor whose open alert the forwarder resolves, and where it
/// says how that went.
struct Removal {
    monitor: MonitorId,
    resolved: oneshot::Sender<Result<(), Stopped>>,
}

/// Resolves the open alert of a removed monitor through the alert
/// forwarder, after every event the scheduler published before it. The
/// forwarder reads the scheduler's events on its own task, so a transition
/// of the monitor's task can still be queued there, not yet handed to the
/// dispatcher, when the task stops: resolved straight at the dispatcher, the
/// alert would be resolved first and that transition would open it again,
/// with nothing left to resolve it.
///
/// While no forwarder runs it resolves at the dispatcher directly: no
/// transition is then on its way to race it.
#[derive(Debug, Clone)]
pub struct Resolver {
    removals: mpsc::Sender<Removal>,
    dispatch: DispatchHandle,
    /// What a resolve is timed by when no forwarder runs.
    clock: Clock,
}

/// The forwarder's side of a [`Resolver`].
#[derive(Debug)]
pub struct Removals(mpsc::Receiver<Removal>);

impl Resolver {
    /// A resolver at `dispatch`, timed by `clock`, and the removals it hands
    /// to the forwarder that is given them.
    pub fn new(dispatch: DispatchHandle, clock: Clock) -> (Self, Removals) {
        let (removals, received) = mpsc::channel(REMOVALS_CAPACITY);
        (Self { removals, dispatch, clock }, Removals(received))
    }

    /// Resolves `monitor`'s open alert once every event the scheduler
    /// published before this call has been handed to the dispatcher, and
    /// returns once the dispatcher has handled the resolve (see
    /// [`DispatchHandle::resolve`]). Called once the monitor's task has
    /// stopped, so each of its transitions comes before the resolve.
    ///
    /// # Errors
    ///
    /// [`Stopped`] when the dispatcher has stopped.
    pub async fn resolve(&self, monitor: &MonitorId) -> Result<(), Stopped> {
        let (resolved, done) = oneshot::channel();
        let removal = Removal { monitor: monitor.clone(), resolved };
        if self.removals.send(removal).await.is_ok()
            && let Ok(resolved) = done.await
        {
            return resolved;
        }
        // No forwarder runs, or it stopped before resolving: no transition
        // is handed on any more.
        self.dispatch.resolve(monitor, self.clock.now()).await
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
    /// Resolves removed monitors' alerts through the forwarder.
    resolver: Resolver,
    /// The forwarder's side of `resolver`, until [`Alerts::forward`] takes
    /// it.
    removals: Option<Removals>,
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
        let senders = senders(&file.alerting, mailer.as_ref(), base_url, clock)?;
        let receivers = Receivers::new(senders, metrics, clock);
        let routes = file.alerting.routes().clone();
        let (changes, _) = broadcast::channel(CHANGES_CAPACITY);
        let store = Announced { store, changes: changes.clone() };
        let (dispatcher, dispatch) =
            Dispatcher::new(routes, store, receivers.clone(), clock, shutdown);
        let dispatcher = dispatcher.with_maintenance(maintenance).run();
        let applied = Applied { alerting: file.alerting.clone(), smtp: file.smtp.clone(), mailer };
        let base_url = base_url.to_owned();
        let (resolver, removals) = Resolver::new(dispatch.clone(), clock);
        let removals = Some(removals);
        let alerts =
            Self { dispatch, resolver, removals, receivers, changes, applied, base_url, clock };
        Ok((alerts, dispatcher))
    }

    /// What resolves a removed monitor's alert, after every event of its
    /// task the forwarder has yet to hand on.
    pub fn resolver(&self) -> Resolver {
        self.resolver.clone()
    }

    /// `state` with the web's view of alerting: the stored alert changes
    /// for the alerts page, and the receivers in force, with test sends
    /// through the running ones. [`Alerts::reload`] lists the receivers it
    /// applies there.
    pub fn wire_web(&self, state: AppState) -> AppState {
        state
            .with_alert_events(self.changes.clone())
            .with_receivers(self.applied.alerting.receivers())
            .with_test_sender(Arc::new(self.receivers.clone()))
    }

    /// Resolves the open alerts of `monitors`, which left the config and
    /// whose tasks have stopped, after every transition those published.
    pub async fn resolve_removed(&self, monitors: Vec<MonitorId>) {
        for monitor in monitors {
            if self.resolver.resolve(&monitor).await.is_err() {
                return;
            }
        }
    }

    /// Applies the receivers and routes of a reloaded `file`, when they
    /// changed, and lists the new receivers in `web`. The mailer is rebuilt,
    /// reading the password again, only when the `[smtp]` table changed.
    /// When the new receivers cannot be built the running ones stay, routes
    /// and listing included, and the error is logged.
    ///
    /// A receiver `file` no longer names keeps its sender until the
    /// dispatcher has regrouped by the new routes, so a group flushing by
    /// the old ones meanwhile still reaches it; then it is dropped.
    pub async fn reload(&mut self, file: &FileConfig, web: &AppState) {
        if file.alerting == self.applied.alerting && file.smtp == self.applied.smtp {
            return;
        }
        let mailer = if file.smtp == self.applied.smtp {
            Ok(self.applied.mailer.clone())
        } else {
            file.smtp.as_ref().map(Mailer::new).transpose().map_err(|e| e.to_string())
        };
        let built = mailer.and_then(|mailer| {
            let senders = senders(&file.alerting, mailer.as_ref(), &self.base_url, self.clock)?;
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
        self.receivers.retain(file.alerting.receivers());
        web.set_receivers(file.alerting.receivers());
        self.applied = Applied { alerting: file.alerting.clone(), smtp: file.smtp.clone(), mailer };
        let receivers = file.alerting.receivers().len();
        tracing::info!(receivers, "reloaded the receivers and their routes");
    }
}

impl Alerts {
    /// Hands the scheduler's `events` to the dispatcher until `shutdown` or
    /// until it stops, reading each transition's monitor from `store`, and
    /// resolves the alerts of the monitors [`Alerts::resolver`] is given in
    /// order with them. Called once: a second forwarder gets no removals.
    pub fn forward(
        &mut self,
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
        let removals = self.removals.take().unwrap_or_else(|| {
            tracing::error!("alerts forwarded twice; the second forwarder resolves no removals");
            Resolver::new(self.dispatch.clone(), self.clock).1
        });
        forwarder.run(events, removals, shutdown)
    }
}

/// What hands the scheduler's events to the dispatcher.
struct Forwarder<S> {
    store: S,
    dispatch: DispatchHandle,
    /// Counts the events missed when it falls behind.
    metrics: Metrics,
    clock: Clock,
}

impl<S: Repo + AlertStore> Forwarder<S> {
    /// Hands each of `events` to the dispatcher until `shutdown` or until
    /// the dispatcher stops, and resolves each of `removals` after the
    /// events published before it. Events missed by falling behind, or
    /// because the store could not read the monitor of a transition, are
    /// counted and followed by a [`Self::resync`], since a lost transition
    /// would leave an alert unfired or unresolved.
    async fn run(
        self,
        mut events: broadcast::Receiver<Event>,
        Removals(mut removals): Removals,
        shutdown: CancellationToken,
    ) {
        loop {
            // A removal first, which hands on the events queued before it
            // itself; removals are rare, so the events are not starved. Once
            // every resolver is gone, `removals` yields `None` and only the
            // events are waited on.
            let next = tokio::select! {
                biased;
                () = shutdown.cancelled() => return,
                Some(removal) = removals.recv() => Next::Removal(removal),
                event = events.recv() => Next::Event(event),
            };
            let handing = async {
                match next {
                    Next::Removal(removal) => Some(self.remove(&mut events, removal).await),
                    Next::Event(Ok(event)) => Some(self.hand(event).await),
                    Next::Event(Err(RecvError::Lagged(missed))) => Some(
                        self.missed(missed, "alerting fell behind and missed scheduler events")
                            .await,
                    ),
                    Next::Event(Err(RecvError::Closed)) => None,
                }
            };
            // A resync waits for the store as long as it takes: shutdown
            // ends that wait too.
            let handed = tokio::select! {
                () = shutdown.cancelled() => return,
                handed = handing => match handed {
                    Some(handed) => handed,
                    None => return,
                },
            };
            if handed.is_err() {
                tracing::warn!("the dispatcher has stopped; alerts are no longer forwarded");
                return;
            }
        }
    }

    /// Resolves the alert of `removal`'s monitor once every event queued in
    /// `events` when it arrived is handed on, and tells the resolver how
    /// that went. The monitor's task stopped before the removal was sent,
    /// so each event it published is among them, and the dispatcher takes
    /// its inputs in order: none of its transitions reaches it after the
    /// resolve. Only those events are handed first, so a busy scheduler
    /// cannot hold the resolve back for good.
    async fn remove(
        &self,
        events: &mut broadcast::Receiver<Event>,
        removal: Removal,
    ) -> Result<(), Stopped> {
        let mut queued = events.len();
        while queued > 0 {
            match events.try_recv() {
                Ok(event) => {
                    queued = queued.saturating_sub(1);
                    self.hand(event).await?;
                }
                // The oldest are lost, and the resync reads the health the
                // stopped task stored.
                Err(TryRecvError::Lagged(missed)) => {
                    queued = queued.saturating_sub(usize::try_from(missed).unwrap_or(usize::MAX));
                    self.missed(missed, "alerting fell behind and missed scheduler events").await?;
                }
                Err(TryRecvError::Empty | TryRecvError::Closed) => break,
            }
        }
        let resolved = self.dispatch.resolve(&removal.monitor, self.clock.now()).await;
        // The resolver may have given up waiting: nobody to tell.
        let _ = removal.resolved.send(resolved);
        resolved
    }

    /// Each transition with its monitor as stored, and a monitor that
    /// starts paused or in maintenance (it was paused, or left the config)
    /// as a resolve of its open alert, as neither emits a transition.
    async fn hand(&self, event: Event) -> Result<(), Stopped> {
        match event {
            Event::Transition { monitor, transition } => match self.read(&monitor).await {
                Ok(Some(monitor)) => self.dispatch.transition(&monitor, transition).await,
                // Deleted meanwhile: its alerts went with it.
                Ok(None) => Ok(()),
                Err(e) => {
                    tracing::error!(
                        monitor = %monitor,
                        error = %e,
                        attempts = READ_ATTEMPTS,
                        "the monitor of a transition cannot be read"
                    );
                    self.missed(1, "a transition was not handed on, as its monitor cannot be read from the store").await
                }
            },
            Event::State { monitor, health: Health::Paused | Health::Maintenance } => {
                self.dispatch.resolve(&monitor, self.clock.now()).await
            }
            // Nothing to alert: a beat is published before its transition,
            // and a monitor that starts up, pending or down again keeps the
            // open alert its being down already gave it.
            Event::Beat(_)
            | Event::State { health: Health::Up | Health::Pending { .. } | Health::Down, .. } => {
                Ok(())
            }
        }
    }

    /// The monitor with `id` as stored: read again after a backoff while
    /// the store cannot read it, so one failed read does not lose a
    /// transition. The error of the last read, once [`READ_ATTEMPTS`] are
    /// used up.
    async fn read(&self, id: &MonitorId) -> valycheck_store::Result<Option<Monitor>> {
        let mut backoff = READ_BACKOFF;
        // The last attempt is made after the loop: no backoff follows it.
        for attempt in 1..READ_ATTEMPTS {
            match self.store.monitor(id).await {
                Ok(monitor) => return Ok(monitor),
                Err(e) => tracing::error!(
                    monitor = %id,
                    error = %e,
                    attempt,
                    attempts = READ_ATTEMPTS,
                    backoff = ?backoff,
                    "cannot read the monitor of a transition, reading it again after the backoff"
                ),
            }
            tokio::time::sleep(backoff).await;
            backoff = backoff.saturating_mul(2).min(READ_MAX_BACKOFF);
        }
        self.store.monitor(id).await
    }

    /// Counts `missed` events lost, logging `why`, and brings the open
    /// alerts back in line with the stored health.
    async fn missed(&self, missed: u64, why: &'static str) -> Result<(), Stopped> {
        tracing::warn!(missed, "{why}; resynchronizing from the store");
        self.metrics.record_missed_events(missed);
        self.resync().await
    }

    /// Brings the open alerts in line with the stored health, the source
    /// of truth: a monitor stored down without an open alert fires one,
    /// from now, and one with an open alert that is no longer down has it
    /// resolved. The dispatcher ignores a fire for a monitor already firing
    /// and a resolve with nothing open, so a transition still on its way
    /// changes nothing twice.
    ///
    /// While the store cannot be read it is read again after a backoff,
    /// doubling up to [`READ_MAX_BACKOFF`], until it can: the store is
    /// away exactly when a resync is needed, and nothing else would correct
    /// the alerts. The forwarder's shutdown ends the wait.
    async fn resync(&self) -> Result<(), Stopped> {
        let mut backoff = READ_BACKOFF;
        let (monitors, down, open) = loop {
            // Three queries whatever the number of monitors, read at once.
            let (monitors, states, open) = tokio::join!(
                self.store.monitors(),
                self.store.states(),
                AlertStore::open_alerts(&self.store),
            );
            match (monitors, states, open) {
                (Ok(monitors), Ok(states), Ok(open)) => {
                    break (monitors, stored(states, Health::Down), open);
                }
                (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => tracing::error!(
                    error = %e,
                    backoff = ?backoff,
                    "alerting not resynchronized, reading the store again after the backoff"
                ),
            }
            tokio::time::sleep(backoff).await;
            backoff = backoff.saturating_mul(2).min(READ_MAX_BACKOFF);
        };
        let open: HashSet<MonitorId> = open.into_iter().map(|(id, _)| id).collect();
        for monitor in monitors {
            match (down.contains(&monitor.id), open.contains(&monitor.id)) {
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

/// What the forwarder hands on next.
enum Next {
    Event(Result<Event, RecvError>),
    Removal(Removal),
}

/// The monitors stored `health`, out of every monitor's stored health.
fn stored(states: Vec<(MonitorId, Health)>, health: Health) -> HashSet<MonitorId> {
    states.into_iter().filter_map(|(id, stored)| (stored == health).then_some(id)).collect()
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    };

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
            check: Check::Tcp(TcpCheck { host: "127.0.0.1".parse().unwrap(), port: 9 }),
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
        let forwarding = tokio::spawn(forwarder.run(behind, no_removals(), shutdown.clone()));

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

    /// The store as the forwarder's [`Repo`], which cannot read a monitor
    /// while `failures` is set, nor every monitor while `listing_failures`
    /// is; everything else it reads, and all the dispatcher writes, go to
    /// the store.
    #[derive(Debug, Clone)]
    struct Flaky {
        store: Store,
        /// How many more reads of a monitor fail.
        failures: Arc<Mutex<usize>>,
        /// How many reads of a monitor were made.
        reads: Arc<AtomicUsize>,
        /// How many more reads of every monitor, as a resync makes, fail.
        listing_failures: Arc<Mutex<usize>>,
        /// How many reads of every monitor were made.
        listings: Arc<AtomicUsize>,
    }

    /// Takes one failure off `failures`: whether there was one left.
    fn fails(failures: &Mutex<usize>) -> bool {
        let mut failures = failures.lock().unwrap();
        let failed = *failures > 0;
        *failures = failures.saturating_sub(1);
        failed
    }

    impl Repo for Flaky {
        fn monitors(&self) -> impl Future<Output = valycheck_store::Result<Vec<Monitor>>> + Send {
            let failed = fails(&self.listing_failures);
            async move {
                self.listings.fetch_add(1, Ordering::SeqCst);
                if failed {
                    Err(valycheck_store::Error::Unsupported("the store is down"))
                } else {
                    self.store.monitors().await
                }
            }
        }

        fn monitor(
            &self,
            id: &MonitorId,
        ) -> impl Future<Output = valycheck_store::Result<Option<Monitor>>> + Send {
            let failed = fails(&self.failures);
            async move {
                self.reads.fetch_add(1, Ordering::SeqCst);
                if failed {
                    Err(valycheck_store::Error::Unsupported("the store is down"))
                } else {
                    self.store.monitor(id).await
                }
            }
        }

        fn state(
            &self,
            id: &MonitorId,
        ) -> impl Future<Output = valycheck_store::Result<Option<Health>>> + Send {
            self.store.state(id)
        }

        fn states(
            &self,
        ) -> impl Future<Output = valycheck_store::Result<Vec<(MonitorId, Health)>>> + Send
        {
            self.store.states()
        }

        fn set_state(
            &self,
            id: &MonitorId,
            health: Health,
        ) -> impl Future<Output = valycheck_store::Result<()>> + Send {
            self.store.set_state(id, health)
        }

        fn append_beat(
            &self,
            beat: &Beat,
        ) -> impl Future<Output = valycheck_store::Result<()>> + Send {
            self.store.append_beat(beat)
        }
    }

    impl AlertStore for Flaky {
        async fn save_alert(
            &self,
            monitor: &MonitorId,
            alert: &Alert,
        ) -> valycheck_store::Result<()> {
            AlertStore::save_alert(&self.store, monitor, alert).await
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

    /// The forwarder's side of a resolver nobody holds: no removal comes.
    fn no_removals() -> Removals {
        Removals(mpsc::channel(1).1)
    }

    #[tokio::test]
    async fn a_removed_monitor_whose_down_transition_is_still_queued_is_left_with_no_open_alert() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("valycheck.db")).await.unwrap();
        let monitor = api(&store).await;
        let id = monitor.id.clone();
        let shutdown = CancellationToken::new();
        let clock = Clock::system();
        let (dispatcher, dispatch) =
            Dispatcher::new(RouteTree::default(), store.clone(), Quiet, clock, shutdown.clone());
        let dispatcher = tokio::spawn(dispatcher.run());
        let (resolver, removals) = Resolver::new(dispatch.clone(), clock);

        // The monitor's task published its transition to down and stopped;
        // the forwarder, behind, has not read it yet when the monitor is
        // removed.
        let (events, behind) = broadcast::channel(4);
        let down = Transition { from: Health::Up, to: Health::Down, at: Timestamp::now() };
        events.send(Event::Transition { monitor: id.clone(), transition: down }).unwrap();
        let removed = id.clone();
        let barrier = resolver.clone();
        let removing = tokio::spawn(async move { resolver.resolve(&removed).await });
        while removals.0.is_empty() {
            tokio::task::yield_now().await;
        }
        let forwarder =
            Forwarder { store: store.clone(), dispatch, metrics: Metrics::default(), clock };
        let forwarding = tokio::spawn(forwarder.run(behind, removals, shutdown.clone()));

        let resolved = tokio::time::timeout(Duration::from_secs(10), removing).await.unwrap();
        resolved.unwrap().unwrap();
        // Once a later removal is resolved, the forwarder has handed on all
        // it read before it, and the dispatcher handled that.
        barrier.resolve(&MonitorId::new("other")).await.unwrap();
        // The transition reached the dispatcher before the resolve, not after.
        assert_eq!(AlertStore::open_alerts(&store).await.unwrap().len(), 0);
        // Handed on, not skipped: nothing is left queued.
        assert_eq!(events.len(), 0);

        shutdown.cancel();
        forwarding.await.unwrap();
        dispatcher.await.unwrap();
        store.close().await;
    }

    /// A running forwarder over a [`Flaky`] store that cannot read a monitor
    /// `failures` more times, nor every monitor `listing_failures` more
    /// times, handed the transition to down of a monitor stored down.
    struct Forwarding {
        /// Keeps the database's directory, and so its file, alive.
        _dir: tempfile::TempDir,
        store: Store,
        id: MonitorId,
        metrics: Metrics,
        reads: Arc<AtomicUsize>,
        listings: Arc<AtomicUsize>,
        shutdown: CancellationToken,
        forwarder: tokio::task::JoinHandle<()>,
        dispatcher: tokio::task::JoinHandle<()>,
    }

    async fn forwarded_after(failures: usize, listing_failures: usize) -> Forwarding {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("valycheck.db")).await.unwrap();
        let monitor = api(&store).await;
        // Stored down, as the scheduler stores a beat before publishing it.
        let verdict = Verdict::Down { reason: "refused".to_owned() };
        let beat = Beat {
            monitor: monitor.id.clone(),
            at: Timestamp::now(),
            outcome: Outcome { verdict, latency: None, cert_expires_at: None },
            health: Health::Down,
        };
        store.append_beat(&beat).await.unwrap();
        let (events, behind) = broadcast::channel(2);
        let down = Transition { from: Health::Up, to: Health::Down, at: Timestamp::now() };
        events.send(Event::Transition { monitor: monitor.id.clone(), transition: down }).unwrap();

        let shutdown = CancellationToken::new();
        let clock = Clock::system();
        let (dispatcher, dispatch) =
            Dispatcher::new(RouteTree::default(), store.clone(), Quiet, clock, shutdown.clone());
        let dispatcher = tokio::spawn(dispatcher.run());
        let metrics = Metrics::default();
        let (reads, listings) = (Arc::default(), Arc::default());
        let flaky = Flaky {
            store: store.clone(),
            failures: Arc::new(Mutex::new(failures)),
            reads: Arc::clone(&reads),
            listing_failures: Arc::new(Mutex::new(listing_failures)),
            listings: Arc::clone(&listings),
        };
        let forwarder = Forwarder { store: flaky, dispatch, metrics: metrics.clone(), clock };
        let forwarding = tokio::spawn(forwarder.run(behind, no_removals(), shutdown.clone()));
        Forwarding {
            _dir: dir,
            store,
            id: monitor.id,
            metrics,
            reads,
            listings,
            shutdown,
            forwarder: forwarding,
            dispatcher,
        }
    }

    impl Forwarding {
        /// The monitors with an open alert, once there is one.
        async fn fired(&self) -> Vec<MonitorId> {
            let fired = async {
                loop {
                    let open = AlertStore::open_alerts(&self.store).await.unwrap();
                    if !open.is_empty() {
                        return open.into_iter().map(|(id, _)| id).collect();
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            };
            tokio::time::timeout(Duration::from_secs(10), fired).await.expect("no alert fired")
        }

        /// How many events the forwarder counted as missed.
        fn missed(&self) -> u64 {
            let text = self.metrics.encode().unwrap();
            text.lines()
                .find_map(|line| line.strip_prefix("valycheck_alerting_missed_events_total "))
                .and_then(|count| count.parse().ok())
                .unwrap_or(0)
        }

        async fn stop(self) {
            self.shutdown.cancel();
            self.forwarder.await.unwrap();
            self.dispatcher.await.unwrap();
            self.store.close().await;
        }
    }

    #[tokio::test]
    async fn a_transition_whose_monitor_cannot_be_read_once_still_fires_its_alert() {
        let f = forwarded_after(1, 0).await;
        assert_eq!(f.fired().await, vec![f.id.clone()]);
        // Read again after the backoff, and lost to nothing.
        assert_eq!(f.reads.load(Ordering::SeqCst), 2);
        assert_eq!(f.missed(), 0);
        f.stop().await;
    }

    #[tokio::test]
    async fn a_transition_whose_monitor_stays_unreadable_is_counted_and_its_alert_fires_by_resync()
    {
        let f = forwarded_after(usize::MAX, 0).await;
        assert_eq!(f.fired().await, vec![f.id.clone()]);
        assert_eq!(f.reads.load(Ordering::SeqCst), READ_ATTEMPTS);
        assert_eq!(f.missed(), 1);
        f.stop().await;
    }

    #[tokio::test]
    async fn a_resync_whose_store_cannot_be_read_once_is_read_again_and_fires_the_alert() {
        let f = forwarded_after(usize::MAX, 1).await;
        assert_eq!(f.fired().await, vec![f.id.clone()]);
        // The first resync read failed; the one after the backoff fired it.
        assert_eq!(f.listings.load(Ordering::SeqCst), 2);
        assert_eq!(f.missed(), 1);
        f.stop().await;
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
        let built =
            |names: &[&str]| senders(&webhooks(names).alerting, None, "", Clock::system()).unwrap();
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

    /// A config with a webhook receiver for each of `names`, every alert
    /// routed to `to`.
    fn routed(names: &[&str], to: &str) -> FileConfig {
        let receivers: Vec<String> = names
            .iter()
            .map(|n| format!("[[receiver]]\nname = \"{n}\"\nwebhook = {{ url = \"https://h\" }}\n"))
            .collect();
        FileConfig::parse(&format!("{}[[route]]\nreceiver = \"{to}\"\n", receivers.concat()))
            .unwrap()
    }

    #[tokio::test]
    async fn a_reload_drops_a_removed_receiver_once_the_new_routes_are_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("valycheck.db")).await.unwrap();
        let shutdown = CancellationToken::new();
        let (_windows, maintenance) = watch::channel(Windows::default());
        let wiring = Wiring {
            store: store.clone(),
            metrics: Metrics::default(),
            clock: Clock::system(),
            maintenance,
            shutdown: shutdown.clone(),
        };
        let (mut alerts, dispatcher) =
            Alerts::start(&routed(&["old", "new"], "old"), "", wiring).unwrap();
        let dispatcher = tokio::spawn(dispatcher);
        let auth = valycheck_web::AuthConfig { secure_cookie: false };
        let web = alerts.wire_web(AppState::new(store.clone(), auth));

        alerts.reload(&routed(&["new"], "new"), &web).await;

        // The dispatcher routes by the new config: only its receivers remain.
        assert_eq!(alerts.receivers.current().keys().collect::<Vec<_>>(), ["new"]);
        let err = alerts.receivers.send_test("old").await.unwrap_err();
        assert!(err.to_string().contains("no receiver is called `old`"), "{err}");

        shutdown.cancel();
        dispatcher.await.unwrap();
        store.close().await;
    }
}
