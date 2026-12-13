//! The dispatcher: turns transitions into alerts and alerts into
//! notifications.
//!
//! A monitor entering maintenance, paused or removed emits no transition, so its
//! caller calls [`DispatchHandle::resolve`]. On start, [`needs_update`] against the
//! restored send log keeps a restart from notifying again about anything already sent.
//! Cancelling abandons in-flight sends unlogged, so their groups flush again after a restart.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use valycheck_core::MonitorId;
#[cfg(test)]
use valycheck_core::{Monitor, Transition};
#[cfg(test)]
use valycheck_store::Store;

mod clock;
mod handle;
mod store;

pub use self::clock::Clock;
#[cfg(test)]
use self::clock::deadline;
use self::handle::Input;
pub use self::handle::{DispatchHandle, Stopped};
pub use self::store::AlertStore;
use crate::group::{Batch, Groups, group_keys, later};
use crate::{
    Alert, AlertState, Fingerprint, GroupKey, Notification, RouteTree, SendError, SendLog, Windows,
};
use crate::{needs_update, on_transition};

const INPUT_CAPACITY: usize = 256;

/// How often muted alerts are rechecked against the windows.
const MUTE_RECHECK: Duration = Duration::from_mins(1);

/// Max concurrent sends; at most one per receiver.
const MAX_SENDS: usize = 16;

/// Sends a notification to its receiver.
pub trait Notifier: Send + Sync + 'static {
    /// Sends `notification` to the receiver it names.
    ///
    /// # Errors
    ///
    /// Why it was not sent; the group is retried after its `group_interval`.
    fn notify(
        &self,
        notification: &Notification,
    ) -> impl Future<Output = Result<(), SendError>> + Send;
}

/// What woke the dispatcher.
enum Wake {
    Input(Option<Input>),
    Sent(SendLog),
    Due,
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
    reports: mpsc::Receiver<SendLog>,
    report_to: mpsc::Sender<SendLog>,
    busy: BTreeSet<String>,
    groups: Groups,
    open: BTreeMap<MonitorId, Alert>,
    last: BTreeMap<(String, GroupKey), SendLog>,
    maintenance: watch::Receiver<Windows>,
    muted: BTreeSet<Fingerprint>,
    recheck: Instant,
}

impl<S: AlertStore, N: Notifier> Dispatcher<S, N> {
    /// A dispatcher routing by `routes` and its handle; nothing runs until [`Dispatcher::run`].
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

    /// Mutes alerts that fire while a window in `maintenance` covers them: stored and
    /// open but in no group. Muted alerts are rechecked every minute.
    #[must_use]
    pub fn with_maintenance(mut self, maintenance: watch::Receiver<Windows>) -> Self {
        self.maintenance = maintenance;
        self
    }

    /// Groups `alert` unless it is muted.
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
                    // Log once, on entering `muted`, not at each recheck.
                    if self.muted.insert(fingerprint) {
                        tracing::info!(%fingerprint, window, "alert muted by a maintenance window");
                    }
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

    fn unmute(&mut self) {
        let now = self.clock.now();
        let open: Vec<Alert> =
            self.open.values().filter(|a| self.muted.contains(&a.fingerprint())).cloned().collect();
        for alert in &open {
            self.group(alert, now);
        }
        self.recheck = self.clock.instant(later(now, MUTE_RECHECK));
    }

    /// Restores stored state, then serves the handle and flushes groups until cancelled.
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

    /// The key `send`'s group has under the routes now. A legacy `<position>:{...}` key maps
    /// to the route at that position only if it still sends to `send`'s receiver; otherwise
    /// `None`, so the group is notified again.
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
                let _ = done.send(());
            }
            Input::Routes(routes, done) => {
                self.regroup(routes);
                let _ = done.send(());
            }
        }
    }

    /// Swaps in `routes` and regroups every alert; logs for groups no longer live are dropped.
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

    /// When the next sendable group is due. Groups held back by a busy receiver or
    /// `MAX_SENDS` are not due again until a send ends.
    fn sendable_due(&self) -> Option<Timestamp> {
        if self.busy.len() >= MAX_SENDS {
            return None;
        }
        self.groups.next_due(&self.busy)
    }

    /// Starts sends for due groups whose receiver is free; busy receivers' groups stay due.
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
                self.groups.flushed(&key, true, now, &batch.resolved);
                self.forget_finished(&key, &log_key);
                continue;
            }
            if !self.busy.insert(batch.notification.receiver.clone()) {
                continue;
            }
            self.start_send(key, batch, now);
        }
    }

    /// Spawns the send of `batch`; cancelling abandons it unreported.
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
            let Some(joined) = joined else {
                send.abort();
                return;
            };
            let error = match joined {
                Ok(result) => result.err().map(|e| e.to_string()),
                Err(_) => Some("the notifier panicked".to_owned()),
            };
            let send = SendLog { receiver, group_key: key, at: now, firing, resolved, error };
            let _ = report_to.send(send).await;
        });
    }

    /// Logs an ended send. Alerts resolved while the send ran stay, to be told next time.
    async fn finish(&mut self, send: SendLog) {
        self.busy.remove(&send.receiver);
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
        self.groups.flushed(&send.group_key, sent, send.at, &send.resolved);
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
        self.forget_finished(&log_key.1, &log_key);
    }

    /// Drops the log of a finished group whose last send had nothing firing.
    fn forget_finished(&mut self, key: &GroupKey, log_key: &(String, GroupKey)) {
        if !self.groups.contains(key)
            && self.last.get(log_key).is_some_and(|send| send.firing.is_empty())
        {
            self.last.remove(log_key);
        }
    }
}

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
