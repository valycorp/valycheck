//! The dispatcher: turns transitions into alerts and alerts into
//! notifications.
//!
//! [`Dispatcher::run`] owns every alert group (see the `group` module) and
//! serves a [`DispatchHandle`] until its [`CancellationToken`] is
//! cancelled. A transition becomes an alert through [`on_transition`]; a
//! monitor that enters maintenance, is paused or is removed emits no
//! transition, so its caller calls [`DispatchHandle::resolve`] instead. Each
//! alert is stored, put into its groups, and each group is flushed on its
//! schedule to its receiver through the [`Notifier`]. Every send attempt is
//! logged with its error, if any. An alert that fires while a maintenance
//! window covers it (see [`Dispatcher::with_maintenance`]) is muted: stored
//! and open, but in no group, so it notifies nobody until no window covers
//! it.
//!
//! On start the dispatcher restores the open alerts and the last successful
//! send of every group from the store, plus the resolved alerts a receiver
//! was told were firing and was not yet told were resolved. A restored group
//! flushes at once, and [`needs_update`] against the restored log keeps a
//! restart from notifying again about anything already sent.
//!
//! Sends run in their own tasks, up to `MAX_SENDS` at once and one per
//! receiver at a time, so a slow receiver delays only its own groups and the
//! dispatcher keeps handling input meanwhile. Cancelling stops the sends in
//! flight: each is abandoned unlogged, so its group is flushed again after a
//! restart.
//!
//! Storage ([`AlertStore`], implemented by [`Store`]) and sending are
//! traits, and time comes from a [`Clock`]: the system's wall clock in
//! production, one that follows tokio's clock in tests, which run under a
//! paused clock with an in-memory store.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use valycheck_core::{Monitor, MonitorId, Transition};
use valycheck_store::{SendRecord, Store, StoredAlert};

use crate::group::{Batch, Groups, group_keys, later};
use crate::{
    Alert, AlertState, Fingerprint, GroupKey, Notification, RouteTree, SendError, SendLog, Windows,
};
use crate::{needs_update, on_transition};

/// How many inputs may wait for the dispatcher.
const INPUT_CAPACITY: usize = 256;

/// How often muted alerts are checked against the windows, to group the
/// ones no window covers any more.
const MUTE_RECHECK: Duration = Duration::from_mins(1);

/// How many sends run at once at most, always one per receiver: with more
/// due together, the rest wait for the first to end.
const MAX_SENDS: usize = 16;

/// Sends a notification to its receiver.
pub trait Notifier: Send + Sync + 'static {
    /// Sends `notification` to the receiver it names.
    ///
    /// # Errors
    ///
    /// Why it was not sent; the notification log keeps its `Display`
    /// text and the group is tried again after its `group_interval`.
    fn notify(
        &self,
        notification: &Notification,
    ) -> impl Future<Output = Result<(), SendError>> + Send;
}

/// What the dispatcher stores: alerts and the notification log.
///
/// The dispatcher never retries a failed store call and never stops on one:
/// it logs the error and carries on with what it holds in memory, as each
/// method's `# Errors` section says.
pub trait AlertStore: Send + Sync + 'static {
    /// Stores `alert` of `monitor`, a new one or the end of a stored one.
    ///
    /// # Errors
    ///
    /// The store's error when the write fails. The dispatcher logs it and
    /// keeps the alert's new state in memory only, grouped and notified as
    /// usual; it is not retried, so a restart loses that state.
    fn save_alert(
        &self,
        monitor: &MonitorId,
        alert: &Alert,
    ) -> impl Future<Output = valycheck_store::Result<()>> + Send;
    /// Every alert still firing.
    ///
    /// # Errors
    ///
    /// The store's error when the read fails. The dispatcher reads this once
    /// at start; on an error it logs it and starts with no open alerts: the
    /// alerts the store holds as firing are not grouped or notified by this
    /// run of the dispatcher.
    fn open_alerts(
        &self,
    ) -> impl Future<Output = valycheck_store::Result<Vec<(MonitorId, Alert)>>> + Send;
    /// The latest alert of each of `fingerprints` that has one.
    ///
    /// # Errors
    ///
    /// The store's error when the read fails. The dispatcher reads this once
    /// at start, for alerts resolved since a receiver was last told they
    /// fired; on an error it logs it and those receivers are not told of the
    /// resolution.
    fn latest_alerts(
        &self,
        fingerprints: &[Fingerprint],
    ) -> impl Future<Output = valycheck_store::Result<Vec<(MonitorId, Alert)>>> + Send;
    /// Appends `send` to the notification log.
    ///
    /// # Errors
    ///
    /// The store's error when the write fails. The dispatcher logs it and
    /// still keeps a successful send in memory, so the group is not notified
    /// again before its next interval, but a restart does not see the send.
    /// It is not retried.
    fn record_send(
        &self,
        send: &SendLog,
    ) -> impl Future<Output = valycheck_store::Result<()>> + Send;
    /// The latest successful send of each receiver and group that still
    /// reported something firing.
    ///
    /// # Errors
    ///
    /// The store's error when the read fails. The dispatcher reads this once
    /// at start; on an error it logs it and starts with an empty log, so
    /// every group with firing alerts is notified again.
    fn last_sends(&self) -> impl Future<Output = valycheck_store::Result<Vec<SendLog>>> + Send;
}

fn alert_to_store(monitor: &MonitorId, alert: &Alert) -> StoredAlert {
    StoredAlert {
        monitor: monitor.clone(),
        fingerprint: alert.fingerprint().get(),
        labels: alert.labels().clone(),
        annotations: alert.annotations().clone(),
        started_at: alert.started_at(),
        ended_at: alert.ended_at(),
    }
}

fn alert_from_store(stored: StoredAlert) -> (MonitorId, Alert) {
    let alert =
        Alert::restore(stored.labels, stored.annotations, stored.started_at, stored.ended_at);
    (stored.monitor, alert)
}

fn send_from_store(record: SendRecord) -> SendLog {
    let fingerprints = |fps: Vec<u64>| fps.into_iter().map(Fingerprint::from_stored).collect();
    SendLog {
        receiver: record.receiver,
        group_key: GroupKey::from_stored(record.group_key),
        at: record.at,
        firing: fingerprints(record.firing),
        resolved: fingerprints(record.resolved),
        error: record.error,
    }
}

impl AlertStore for Store {
    async fn save_alert(&self, monitor: &MonitorId, alert: &Alert) -> valycheck_store::Result<()> {
        Self::save_alert(self, &alert_to_store(monitor, alert)).await
    }

    async fn open_alerts(&self) -> valycheck_store::Result<Vec<(MonitorId, Alert)>> {
        Ok(Self::open_alerts(self).await?.into_iter().map(alert_from_store).collect())
    }

    async fn latest_alerts(
        &self,
        fingerprints: &[Fingerprint],
    ) -> valycheck_store::Result<Vec<(MonitorId, Alert)>> {
        let raw: Vec<u64> = fingerprints.iter().map(|fp| fp.get()).collect();
        Ok(Self::latest_alerts(self, &raw).await?.into_iter().map(alert_from_store).collect())
    }

    async fn record_send(&self, send: &SendLog) -> valycheck_store::Result<()> {
        let fingerprints = |fps: &BTreeSet<Fingerprint>| fps.iter().map(|fp| fp.get()).collect();
        let record = SendRecord {
            receiver: send.receiver.clone(),
            group_key: send.group_key.as_str().to_owned(),
            at: send.at,
            firing: fingerprints(&send.firing),
            resolved: fingerprints(&send.resolved),
            error: send.error.clone(),
        };
        Self::record_send(self, &record).await
    }

    async fn last_sends(&self) -> valycheck_store::Result<Vec<SendLog>> {
        Ok(Self::last_sends(self).await?.into_iter().map(send_from_store).collect())
    }
}

/// The dispatcher's wall-clock time.
///
/// [`Clock::system`] reads the system's wall clock on every call, so it
/// follows NTP steps and time lost while the host was suspended.
/// [`Clock::starting_at`] reads a fixed origin plus however far tokio's
/// clock has moved since, so under a paused tokio clock it moves only when
/// tokio's does; it is meant for tests.
///
/// Deadlines are tokio (monotonic) instants, computed from the wall-clock
/// distance at the moment they are set. A wall-clock step while the
/// dispatcher sleeps towards one moves the wake-up by the step; the next
/// wake-up reads the clock again, so the error does not accumulate.
#[derive(Debug, Clone, Copy)]
pub struct Clock(Source);

#[derive(Debug, Clone, Copy)]
enum Source {
    System,
    Tokio { origin: Timestamp, start: Instant },
}

impl Clock {
    /// A clock that reads `origin` now and then follows tokio's clock.
    #[must_use]
    pub fn starting_at(origin: Timestamp) -> Self {
        Self(Source::Tokio { origin, start: Instant::now() })
    }

    /// A clock that reads the system time.
    #[must_use]
    pub const fn system() -> Self {
        Self(Source::System)
    }

    /// The time now.
    #[must_use]
    pub fn now(&self) -> Timestamp {
        match self.0 {
            Source::System => Timestamp::now(),
            Source::Tokio { origin, start } => later(origin, start.elapsed()),
        }
    }

    /// The tokio instant at which the clock reads `at`; now for a time in
    /// the past.
    fn instant(&self, at: Timestamp) -> Instant {
        let ahead = Duration::try_from(at.duration_since(self.now())).unwrap_or_default();
        deadline(Instant::now(), ahead)
    }
}

/// The instant `ahead` of `now`; a year ahead when that is past the latest
/// instant the platform can hold, and `now` when even that is.
fn deadline(now: Instant, ahead: Duration) -> Instant {
    now.checked_add(ahead)
        .or_else(|| now.checked_add(Duration::from_hours(24 * 365)))
        .unwrap_or(now)
}

/// The dispatcher has stopped and takes no more input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stopped;

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the dispatcher has stopped")
    }
}

impl std::error::Error for Stopped {}

/// How the send of one group ended, for the dispatcher to log and to close
/// the flush it was part of.
#[derive(Debug)]
struct Report {
    /// The receiver sent to.
    receiver: String,
    /// The group sent.
    group_key: GroupKey,
    /// When the flush that sent it started; the send is logged at it.
    at: Timestamp,
    /// The alerts it reported firing and resolved.
    firing: BTreeSet<Fingerprint>,
    resolved: BTreeSet<Fingerprint>,
    /// Why it failed; `None` when it was sent.
    error: Option<String>,
}

#[derive(Debug)]
enum Input {
    Transition(Box<Monitor>, Transition),
    /// Answered once the alert is resolved and stored.
    Resolve(MonitorId, Timestamp, oneshot::Sender<()>),
    /// Answered once every alert is regrouped by the routes.
    Routes(RouteTree, oneshot::Sender<()>),
}

/// The cheap, cloneable side of the dispatcher.
#[derive(Debug, Clone)]
pub struct DispatchHandle {
    inputs: mpsc::Sender<Input>,
}

impl DispatchHandle {
    /// Hands `monitor`'s `transition` to the dispatcher, which fires an
    /// alert on a transition to down and resolves the open one on a
    /// transition from down.
    ///
    /// # Errors
    ///
    /// [`Stopped`] when the dispatcher has stopped.
    pub async fn transition(
        &self,
        monitor: &Monitor,
        transition: Transition,
    ) -> Result<(), Stopped> {
        let input = Input::Transition(Box::new(monitor.clone()), transition);
        self.inputs.send(input).await.map_err(|_| Stopped)
    }

    /// Resolves `monitor`'s open alert, if any, at `at`, and returns once
    /// the dispatcher has handled it: the resolved alert is stored, or the
    /// store write failed and was logged, the alert then resolved in memory
    /// only (see [`AlertStore::save_alert`]). For a monitor that enters maintenance,
    /// is paused or is removed: none of those emits a transition, and leaving
    /// them starts again from up, so without this its alert would fire
    /// forever. A monitor about to be deleted is resolved first, so the
    /// write lands before its alerts are deleted with it.
    ///
    /// # Errors
    ///
    /// [`Stopped`] when the dispatcher has stopped. A failed store write is
    /// not an error here: the dispatcher logs it and this returns `Ok`.
    pub async fn resolve(&self, monitor: &MonitorId, at: Timestamp) -> Result<(), Stopped> {
        let (done, stored) = oneshot::channel();
        self.inputs.send(Input::Resolve(monitor.clone(), at, done)).await.map_err(|_| Stopped)?;
        stored.await.map_err(|_| Stopped)
    }

    /// Routes every alert by `routes` from now on: the open alerts, and
    /// the resolved ones not yet notified, are regrouped at once. A group
    /// whose route keeps what it matches and where it sends keeps its
    /// notification log, so it is not notified again, whatever position the
    /// route moves to; a receiver that gains a group hears about it after
    /// the group's `group_wait`, counted from each alert's start. A receiver
    /// that loses a group is not told about it again, as Alertmanager does
    /// on a reload.
    ///
    /// Returns once the dispatcher has regrouped the alerts, so no group
    /// is flushed by the old routes from then on: a caller may retire what
    /// only the old routes sent to.
    ///
    /// # Errors
    ///
    /// [`Stopped`] when the dispatcher has stopped.
    pub async fn set_routes(&self, routes: RouteTree) -> Result<(), Stopped> {
        let (done, regrouped) = oneshot::channel();
        self.inputs.send(Input::Routes(routes, done)).await.map_err(|_| Stopped)?;
        regrouped.await.map_err(|_| Stopped)
    }
}

/// What woke the dispatcher.
enum Wake {
    Input(Option<Input>),
    /// A send ended.
    Sent(Report),
    Due,
    /// Time to check the muted alerts against the windows again.
    Recheck,
    Stop,
}

/// The dispatcher: owns the alerts and their groups.
#[derive(Debug)]
pub struct Dispatcher<S, N> {
    routes: RouteTree,
    store: S,
    notifier: Arc<N>,
    clock: Clock,
    inputs: mpsc::Receiver<Input>,
    cancel: CancellationToken,
    /// How the tasks running sends report back to the dispatcher.
    reports: mpsc::Receiver<Report>,
    report_to: mpsc::Sender<Report>,
    /// The receivers with a send in flight.
    busy: BTreeSet<String>,
    groups: Groups,
    /// The firing alert of each monitor that has one.
    open: BTreeMap<MonitorId, Alert>,
    /// The last successful send of each receiver and group.
    last: BTreeMap<(String, GroupKey), SendLog>,
    /// The maintenance windows in force.
    maintenance: watch::Receiver<Windows>,
    /// The open alerts muted by a window: in no group.
    muted: BTreeSet<Fingerprint>,
    /// When the muted alerts are checked against the windows next.
    recheck: Instant,
}

impl<S: AlertStore, N: Notifier> Dispatcher<S, N> {
    /// A dispatcher routing by `routes` and its handle. Nothing runs until
    /// [`Dispatcher::run`].
    #[must_use]
    pub fn new(
        routes: RouteTree,
        store: S,
        notifier: N,
        clock: Clock,
        cancel: CancellationToken,
    ) -> (Self, DispatchHandle) {
        let (tx, inputs) = mpsc::channel(INPUT_CAPACITY);
        // Every send in flight has a slot, so a report never waits.
        let (report_to, reports) = mpsc::channel(MAX_SENDS);
        let dispatcher = Self {
            routes,
            store,
            notifier: Arc::new(notifier),
            clock,
            inputs,
            cancel,
            reports,
            report_to,
            busy: BTreeSet::new(),
            groups: Groups::default(),
            open: BTreeMap::new(),
            last: BTreeMap::new(),
            maintenance: watch::channel(Windows::default()).1,
            muted: BTreeSet::new(),
            recheck: Instant::now(),
        };
        (dispatcher, DispatchHandle { inputs: tx })
    }

    /// The same dispatcher muting the alerts that fire while one of the
    /// windows `maintenance` holds covers them: such an alert is stored and
    /// stays open, but joins no group, so no receiver hears it fire, and
    /// its resolution joins none either unless a receiver was told it fired
    /// (before a restart). Windows are read as each alert is grouped, so a
    /// change applies to the alerts grouped after it; a muted alert still
    /// firing is grouped, as any is, once no window covers it, checked
    /// every minute.
    #[must_use]
    pub fn with_maintenance(mut self, maintenance: watch::Receiver<Windows>) -> Self {
        self.maintenance = maintenance;
        self
    }

    /// Puts `alert` into the groups of the routes that handle it, unless it
    /// is muted: firing while a maintenance window covers it, or the
    /// resolution of a muted alert no receiver was told fired.
    fn group(&mut self, alert: &Alert, now: Timestamp) {
        let fingerprint = alert.fingerprint();
        match alert.state() {
            AlertState::Firing => {
                let window = self
                    .maintenance
                    .borrow()
                    .covering(alert.labels(), now)
                    .map(|window| window.name().to_owned());
                if let Some(window) = window {
                    tracing::info!(%fingerprint, window, "alert muted by a maintenance window");
                    self.muted.insert(fingerprint);
                    return;
                }
                self.muted.remove(&fingerprint);
            }
            AlertState::Resolved => {
                let told = || self.last.values().any(|send| send.firing.contains(&fingerprint));
                if self.muted.remove(&fingerprint) && !told() {
                    return;
                }
            }
        }
        self.groups.insert(&self.routes, alert, now);
    }

    /// Groups the muted alerts that no window covers any more.
    fn unmute(&mut self) {
        let now = self.clock.now();
        let open: Vec<Alert> =
            self.open.values().filter(|a| self.muted.contains(&a.fingerprint())).cloned().collect();
        for alert in &open {
            self.group(alert, now);
        }
        self.recheck = self.clock.instant(later(now, MUTE_RECHECK));
    }

    /// Restores the stored state, then serves the handle and flushes groups
    /// until cancelled. Once every handle is dropped it keeps flushing what
    /// it has.
    pub async fn run(mut self) {
        self.restore().await;
        let cancel = self.cancel.clone();
        let mut listening = true;
        loop {
            let due = self.sendable_due().map(|at| self.clock.instant(at));
            let recheck = (!self.muted.is_empty()).then_some(self.recheck);
            let wake = tokio::select! {
                () = cancel.cancelled() => Wake::Stop,
                input = self.inputs.recv(), if listening => Wake::Input(input),
                Some(report) = self.reports.recv(), if !self.busy.is_empty() => Wake::Sent(report),
                () = sleep_until(due) => Wake::Due,
                () = sleep_until(recheck) => Wake::Recheck,
            };
            match wake {
                Wake::Stop => return,
                Wake::Input(Some(input)) => self.handle(input).await,
                Wake::Input(None) => listening = false,
                Wake::Due => self.flush_due(),
                Wake::Sent(report) => self.finish(report).await,
                Wake::Recheck => self.unmute(),
            }
            if cancel.is_cancelled() {
                return;
            }
        }
    }

    async fn restore(&mut self) {
        let now = self.clock.now();
        match self.store.last_sends().await {
            Ok(sends) => {
                for mut send in sends {
                    // A key read under another identity is that of no group.
                    let Some(key) = self.current_key(&send) else {
                        continue;
                    };
                    send.group_key = key;
                    self.last.insert((send.receiver.clone(), send.group_key.clone()), send);
                }
            }
            Err(e) => tracing::error!(error = %e, "cannot restore the notification log"),
        }
        let open = self.store.open_alerts().await.unwrap_or_else(|e| {
            tracing::error!(error = %e, "cannot restore open alerts");
            Vec::new()
        });
        let open_fps: BTreeSet<Fingerprint> = open.iter().map(|(_, a)| a.fingerprint()).collect();
        // Told firing, no longer open: resolved while the receiver still
        // waits to hear so.
        let told: Vec<Fingerprint> = self
            .last
            .values()
            .flat_map(|send| send.firing.iter().copied())
            .filter(|fp| !open_fps.contains(fp))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let resolved = self.store.latest_alerts(&told).await.unwrap_or_else(|e| {
            tracing::error!(error = %e, "cannot restore resolved alerts");
            Vec::new()
        });
        for (monitor, alert) in open {
            self.group(&alert, now);
            self.open.insert(monitor, alert);
        }
        for (_, alert) in resolved.into_iter().filter(|(_, a)| a.state() == AlertState::Resolved) {
            self.group(&alert, now);
        }
    }

    /// The key `send`'s group has under the routes now. A key written before
    /// a route's matchers and receiver identified it holds the route's
    /// position, as `<position>:{...}`: it is read as the key of the route
    /// at that position when the route still sends to `send`'s receiver, and
    /// as none when no route does or it sends elsewhere, so that the group
    /// is notified again, like any group without a log. The stored rows are
    /// left as they are.
    fn current_key(&self, send: &SendLog) -> Option<GroupKey> {
        let stored = send.group_key.as_str();
        let Some((position, labels)) = stored.split_once(':') else {
            return Some(send.group_key.clone());
        };
        if position.is_empty() || !position.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
            return Some(send.group_key.clone());
        }
        let route = self.routes.by_path(position)?;
        (route.receiver() == send.receiver)
            .then(|| GroupKey::from_stored(format!("{}:{labels}", route.id())))
    }

    async fn handle(&mut self, input: Input) {
        match input {
            Input::Transition(monitor, transition) => {
                let open = self.open.get(&monitor.id);
                if let Some(alert) = on_transition(&monitor, &transition, open) {
                    self.update(monitor.id, alert).await;
                }
            }
            Input::Resolve(monitor, at, done) => {
                if let Some(mut alert) = self.open.get(&monitor).cloned() {
                    alert.resolve(at);
                    self.update(monitor, alert).await;
                }
                // The caller may have given up waiting; nothing to do then.
                let _ = done.send(());
            }
            Input::Routes(routes, done) => {
                self.regroup(routes);
                // The caller may have given up waiting; nothing to do then.
                let _ = done.send(());
            }
        }
    }

    /// Swaps in `routes` and puts every alert in a group, or open, into
    /// the groups `routes` give it. The log of a receiver and group that
    /// `routes` no longer give any of those alerts is dropped.
    fn regroup(&mut self, routes: RouteTree) {
        let now = self.clock.now();
        let mut alerts = self.groups.alerts();
        for alert in self.open.values() {
            alerts.insert(alert.fingerprint(), alert.clone());
        }
        self.routes = routes;
        self.groups = Groups::default();
        let mut live = BTreeSet::new();
        for alert in alerts.values() {
            live.extend(group_keys(&self.routes, alert));
            self.group(alert, now);
        }
        self.last.retain(|key, _| live.contains(key));
    }

    /// Records `alert`'s new state: in memory, in the store and in its
    /// groups.
    async fn update(&mut self, monitor: MonitorId, alert: Alert) {
        if let Err(e) = self.store.save_alert(&monitor, &alert).await {
            tracing::error!(monitor = %monitor, error = %e, "cannot store alert");
        }
        self.group(&alert, self.clock.now());
        match alert.state() {
            AlertState::Firing => self.open.insert(monitor, alert),
            AlertState::Resolved => self.open.remove(&monitor),
        };
    }

    /// When the next group that can be sent is due. A receiver busy with a
    /// send gets no second one until it ends, and no more than
    /// `MAX_SENDS` run at once, so a group held back for either reason is
    /// not due again until a send ends.
    fn sendable_due(&self) -> Option<Timestamp> {
        if self.busy.len() >= MAX_SENDS {
            return None;
        }
        self.groups.next_due(&self.busy)
    }

    /// Starts the sends of the groups due now whose receiver is free, in
    /// group order. A group whose receiver is busy stays due: it is sent
    /// once that send ends. Stops at the first group once cancelled.
    fn flush_due(&mut self) {
        let now = self.clock.now();
        for key in self.groups.due(now) {
            if self.cancel.is_cancelled() {
                return;
            }
            let Some(batch) = self.groups.batch(&key) else {
                continue;
            };
            if self.busy.len() >= MAX_SENDS {
                return;
            }
            let log_key = (batch.notification.receiver.clone(), key.clone());
            let last = self.last.get(&log_key);
            if !needs_update(last, &batch.firing, &batch.resolved, batch.repeat, now) {
                // Nothing to tell: the resolved alerts are news to nobody.
                self.groups.flushed(&key, true, now, &batch.resolved);
                self.forget_finished(&key, &log_key);
                continue;
            }
            // A receiver with a send in flight gets no second one: the
            // group stays due until that send ends.
            if !self.busy.insert(batch.notification.receiver.clone()) {
                continue;
            }
            self.start_send(key, batch, now);
        }
    }

    /// Starts the send of `batch`, flushed at `now`, in its own task; the
    /// dispatcher hears how it ended through its reports. Cancelling
    /// abandons it: it is dropped, and not reported.
    fn start_send(&self, key: GroupKey, batch: Batch, now: Timestamp) {
        let Batch { notification, firing, resolved, repeat: _ } = batch;
        let (notifier, cancel, report_to) =
            (Arc::clone(&self.notifier), self.cancel.clone(), self.report_to.clone());
        let receiver = notification.receiver.clone();
        tokio::spawn(async move {
            let mut send = tokio::spawn(async move { notifier.notify(&notification).await });
            let joined = tokio::select! {
                () = cancel.cancelled() => None,
                joined = &mut send => Some(joined),
            };
            // Cancelled: the send is abandoned, and not reported.
            let Some(joined) = joined else {
                send.abort();
                return;
            };
            let error = match joined {
                Ok(result) => result.err().map(|e| e.to_string()),
                // A notifier that panicked: logged as a failed send, like any other.
                Err(_) => Some("the notifier panicked".to_owned()),
            };
            let report = Report { receiver, group_key: key, at: now, firing, resolved, error };
            // The dispatcher is gone: nothing waits for the report.
            let _ = report_to.send(report).await;
        });
    }

    /// Logs a send that ended and closes the flush it was part of: the
    /// group is done when its receiver has what it needs, and the resolved
    /// alerts the receiver was told about leave it. Alerts resolved while
    /// the send ran stay, to be told about next time.
    async fn finish(&mut self, report: Report) {
        let Report { receiver, group_key: key, at, firing, resolved, error } = report;
        self.busy.remove(&receiver);
        let send = SendLog {
            receiver,
            group_key: key.clone(),
            at,
            firing,
            resolved: resolved.clone(),
            error,
        };
        let log_key = (send.receiver.clone(), send.group_key.clone());
        if let Err(e) = self.store.record_send(&send).await {
            tracing::error!(
                receiver = %send.receiver,
                group = %send.group_key,
                error = %e,
                "cannot log notification"
            );
        }
        let sent = send.error.is_none();
        if let Some(error) = &send.error {
            tracing::warn!(
                receiver = %send.receiver,
                group = %send.group_key,
                error = %error,
                "send failed"
            );
        } else {
            self.last.insert(log_key.clone(), send);
        }
        self.groups.flushed(&key, sent, at, &resolved);
        self.forget_finished(&key, &log_key);
    }

    /// A finished group's last send reported nothing firing, so nothing
    /// needs it: a restart would not restore it either.
    fn forget_finished(&mut self, key: &GroupKey, log_key: &(String, GroupKey)) {
        if !self.groups.contains(key)
            && self.last.get(log_key).is_some_and(|send| send.firing.is_empty())
        {
            self.last.remove(log_key);
        }
    }
}

/// Sleeps until `at`, or forever without one.
async fn sleep_until(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
pub(crate) mod fake;
#[cfg(test)]
mod tests;
