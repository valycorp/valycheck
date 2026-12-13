//! Alerting in the running binary: the receivers behind one [`Notifier`],
//! the dispatcher fed from the scheduler's events, and both reloaded on
//! SIGHUP.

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

/// Reads of a transition's monitor before it counts as missed and a resync
/// corrects the alerts instead.
const READ_ATTEMPTS: usize = 3;
/// Retry delay for store reads, doubling up to [`READ_MAX_BACKOFF`].
const READ_BACKOFF: Duration = Duration::from_millis(250);
const READ_MAX_BACKOFF: Duration = Duration::from_secs(2);

/// One per delete or reload in flight, so a handful.
const REMOVALS_CAPACITY: usize = 16;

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

type Senders = BTreeMap<String, Sender>;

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

/// The dispatcher's [`Notifier`], counting sends in
/// `valycheck_notifications_total`. Clones share the receivers a reload swaps.
#[derive(Debug, Clone)]
pub struct Receivers {
    /// Replaced whole on a reload: a watch channel has no lock to poison.
    current: Arc<watch::Sender<Arc<Senders>>>,
    metrics: Metrics,
    clock: Clock,
}

impl Receivers {
    fn new(senders: Senders, metrics: Metrics, clock: Clock) -> Self {
        Self { current: Arc::new(watch::Sender::new(Arc::new(senders))), metrics, clock }
    }

    fn current(&self) -> Arc<Senders> {
        Arc::clone(&self.current.borrow())
    }

    /// Keeps old receivers `senders` does not name: until the dispatcher has
    /// the new routes, a group may still flush to one of them.
    fn replace(&self, mut senders: Senders) {
        self.current.send_modify(|current| {
            for (name, sender) in current.iter() {
                senders.entry(name.clone()).or_insert_with(|| sender.clone());
            }
            *current = Arc::new(senders);
        });
    }

    /// Call only once the dispatcher routes by `configured`.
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

/// The web logs test sends and their failures, so nothing is logged here.
impl TestSender for Receivers {
    fn send_test<'a>(&'a self, receiver: &'a str) -> TestFuture<'a> {
        Box::pin(async move {
            let notification = Notification::test(receiver, self.clock.now());
            self.notify(&notification).await.map_err(Into::into)
        })
    }
}

/// The store, sending an [`AlertChanged`] after each stored alert.
#[derive(Debug, Clone)]
struct Announced {
    store: Store,
    changes: broadcast::Sender<AlertChanged>,
}

impl AlertStore for Announced {
    async fn save_alert(&self, monitor: &MonitorId, alert: &Alert) -> valycheck_store::Result<()> {
        AlertStore::save_alert(&self.store, monitor, alert).await?;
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

struct Removal {
    monitor: MonitorId,
    resolved: oneshot::Sender<Result<(), Stopped>>,
}

/// Resolves a removed monitor's open alert through the forwarder.
///
/// A transition may still be queued in the forwarder when the task stops;
/// resolving straight at the dispatcher would let it reopen the alert.
#[derive(Debug, Clone)]
pub struct Resolver {
    removals: mpsc::Sender<Removal>,
    dispatch: DispatchHandle,
    clock: Clock,
}

/// The forwarder's side of a [`Resolver`].
#[derive(Debug)]
pub struct Removals(mpsc::Receiver<Removal>);

impl Resolver {
    /// A resolver and the removals it hands to the forwarder.
    pub fn new(dispatch: DispatchHandle, clock: Clock) -> (Self, Removals) {
        let (removals, received) = mpsc::channel(REMOVALS_CAPACITY);
        (Self { removals, dispatch, clock }, Removals(received))
    }

    /// Resolves `monitor`'s open alert after every event published before
    /// this call. Call once the monitor's task has stopped.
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
        // No forwarder runs, so no transition can race the resolve.
        self.dispatch.resolve(monitor, self.clock.now()).await
    }
}

struct Applied {
    alerting: Alerting,
    smtp: Option<Smtp>,
    mailer: Option<Mailer>,
}

/// What alerting runs over, as [`Alerts::start`] takes it.
pub struct Wiring {
    pub store: Store,
    pub metrics: Metrics,
    pub clock: Clock,
    pub maintenance: watch::Receiver<Windows>,
    pub shutdown: CancellationToken,
}

/// The running alerting: the dispatcher's handle and its receivers.
pub struct Alerts {
    dispatch: DispatchHandle,
    resolver: Resolver,
    /// Taken by [`Alerts::forward`].
    removals: Option<Removals>,
    receivers: Receivers,
    changes: broadcast::Sender<AlertChanged>,
    applied: Applied,
    base_url: String,
    clock: Clock,
}

impl Alerts {
    /// Builds the receivers and the dispatcher, returned for the caller to run.
    ///
    /// # Errors
    ///
    /// When the mailer cannot be built (SMTP password unset, or TLS setup fails).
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

    /// Resolves removed monitors' alerts after their queued events.
    pub fn resolver(&self) -> Resolver {
        self.resolver.clone()
    }

    /// `state` with the alert changes feed and the running receivers.
    pub fn wire_web(&self, state: AppState) -> AppState {
        state
            .with_alert_events(self.changes.clone())
            .with_receivers(self.applied.alerting.receivers())
            .with_test_sender(Arc::new(self.receivers.clone()))
    }

    /// Resolves the open alerts of removed `monitors` whose tasks have stopped.
    pub async fn resolve_removed(&self, monitors: Vec<MonitorId>) {
        for monitor in monitors {
            if self.resolver.resolve(&monitor).await.is_err() {
                return;
            }
        }
    }

    /// Applies a reloaded `file`'s receivers and routes; on a build error the
    /// running ones stay. The mailer is rebuilt only when `[smtp]` changed.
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
    /// Hands the scheduler's `events` to the dispatcher until `shutdown`.
    /// Call once: a second forwarder gets no removals.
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

struct Forwarder<S> {
    store: S,
    dispatch: DispatchHandle,
    metrics: Metrics,
    clock: Clock,
}

impl<S: Repo + AlertStore> Forwarder<S> {
    /// Missed events are counted and followed by a [`Self::resync`], since a
    /// lost transition would leave an alert unfired or unresolved.
    async fn run(
        self,
        mut events: broadcast::Receiver<Event>,
        Removals(mut removals): Removals,
        shutdown: CancellationToken,
    ) {
        loop {
            // Removals first: rare, and each hands on the events queued before it.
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
            // A resync waits for the store indefinitely; shutdown ends it.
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

    /// Hands on the events queued when `removal` arrived, then resolves. The
    /// task stopped before, so all its events are among them; handing only
    /// those keeps a busy scheduler from delaying the resolve forever.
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
                // The resync reads the health the stopped task stored.
                Err(TryRecvError::Lagged(missed)) => {
                    queued = queued.saturating_sub(usize::try_from(missed).unwrap_or(usize::MAX));
                    self.missed(missed, "alerting fell behind and missed scheduler events").await?;
                }
                Err(TryRecvError::Empty | TryRecvError::Closed) => break,
            }
        }
        let resolved = self.dispatch.resolve(&removal.monitor, self.clock.now()).await;
        let _ = removal.resolved.send(resolved);
        resolved
    }

    /// A monitor starting paused or in maintenance becomes a resolve, as
    /// neither emits a transition.
    async fn hand(&self, event: Event) -> Result<(), Stopped> {
        match event {
            Event::Transition { monitor, transition } => match self.read(&monitor).await {
                Ok(Some(monitor)) => self.dispatch.transition(&monitor, transition).await,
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
            // A beat precedes its transition; a start keeps any open alert.
            Event::Beat(_)
            | Event::State { health: Health::Up | Health::Pending { .. } | Health::Down, .. } => {
                Ok(())
            }
        }
    }

    /// Retries with backoff, up to [`READ_ATTEMPTS`], so one failed read does
    /// not lose a transition.
    async fn read(&self, id: &MonitorId) -> valycheck_store::Result<Option<Monitor>> {
        let mut backoff = READ_BACKOFF;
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

    async fn missed(&self, missed: u64, why: &'static str) -> Result<(), Stopped> {
        tracing::warn!(missed, "{why}; resynchronizing from the store");
        self.metrics.record_missed_events(missed);
        self.resync().await
    }

    /// Brings the open alerts in line with the stored health. Fires and
    /// resolves are idempotent, so a transition still on its way is harmless.
    /// Retries the store until it reads: nothing else would correct the alerts.
    async fn resync(&self) -> Result<(), Stopped> {
        let mut backoff = READ_BACKOFF;
        let (monitors, down, open) = loop {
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

enum Next {
    Event(Result<Event, RecvError>),
    Removal(Removal),
}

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
        assert_eq!(AlertStore::open_alerts(&store).await.unwrap().len(), 1);

        alert.resolve(Timestamp::now());
        store.save_alert(&monitor.id, &alert).await.unwrap();
        assert_eq!(announced.try_recv().unwrap(), changed);
        assert_eq!(AlertStore::open_alerts(&store).await.unwrap().len(), 0);

        drop(announced);
        store.save_alert(&monitor.id, &alert).await.unwrap();
        store.store.close().await;
    }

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

        // Enough events to push the transition out before the forwarder reads.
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

    /// The store, failing monitor reads while `failures` and listings while
    /// `listing_failures` are nonzero.
    #[derive(Debug, Clone)]
    struct Flaky {
        store: Store,
        failures: Arc<Mutex<usize>>,
        reads: Arc<AtomicUsize>,
        listing_failures: Arc<Mutex<usize>>,
        listings: Arc<AtomicUsize>,
    }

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

        // The forwarder has not read the transition when the monitor is removed.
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
        // A later removal resolved means everything before it was handled.
        barrier.resolve(&MonitorId::new("other")).await.unwrap();
        // The transition reached the dispatcher before the resolve, not after.
        assert_eq!(AlertStore::open_alerts(&store).await.unwrap().len(), 0);
        assert_eq!(events.len(), 0);

        shutdown.cancel();
        forwarding.await.unwrap();
        dispatcher.await.unwrap();
        store.close().await;
    }

    /// A forwarder over a [`Flaky`] store, handed a down transition.
    struct Forwarding {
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
        assert_eq!(shared.current().keys().collect::<Vec<_>>(), ["a", "b"]);

        let unknown = Notification::test("c", Timestamp::now());
        let err = shared.notify(&unknown).await.unwrap_err();
        assert_eq!(err.to_string(), "no receiver is called `c`");
        let text = metrics.encode().unwrap();
        let line = "valycheck_notifications_total{receiver=\"c\",result=\"failure\"} 1";
        assert!(text.lines().any(|l| l == line), "{text}");
    }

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
