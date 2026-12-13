//! The scheduler: one task per monitor, supervised.
//!
//! A monitor task restores its health, waits a jittered first tick, then
//! checks and publishes [`Event`]s; a task whose check panicked is restarted.

use std::{
    collections::{HashMap, HashSet},
    hash::{BuildHasher, RandomState},
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use jiff::Timestamp;
use tokio::{
    sync::{broadcast, mpsc, oneshot, watch},
    task::{self, JoinError, JoinSet},
    time::{Instant, Interval as Ticks, MissedTickBehavior},
};
use tokio_util::sync::CancellationToken;
pub use valycheck_core::Event;
use valycheck_core::{
    Beat, Check, Health, Interval, Monitor, MonitorId, Outcome, PushCheck, Source, Verdict, step,
};
use valycheck_notify::{Clock, Windows, alert_labels};
use valycheck_store::Store;
use valycheck_web::{Metrics, PushSink, UnknownToken};

use crate::config::{self, Diff, FileConfig};

const COMMAND_CAPACITY: usize = 64;
const EVENT_CAPACITY: usize = 1024;
/// How many push reports may wait for a monitor task; more are dropped.
const PUSH_CAPACITY: usize = 16;
/// Restart delay after a task panicked, so a check that always panics does not spin.
const RESTART_BACKOFF: Duration = Duration::from_secs(10);
/// First retry delay when stored health cannot be read; doubles up to
/// [`RESTART_BACKOFF`].
const RESTORE_BACKOFF: Duration = Duration::from_millis(250);

pub trait Runner: Send + Sync + 'static {
    /// Never called for push checks.
    fn run(&self, check: &Check) -> impl Future<Output = Outcome> + Send;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Checks;

impl Runner for Checks {
    async fn run(&self, check: &Check) -> Outcome {
        valycheck_checks::run(check).await
    }
}

/// What the scheduler and the alert forwarder read and write.
pub trait Repo: Send + Sync + 'static {
    fn monitors(&self) -> impl Future<Output = valycheck_store::Result<Vec<Monitor>>> + Send;
    fn monitor(
        &self,
        id: &MonitorId,
    ) -> impl Future<Output = valycheck_store::Result<Option<Monitor>>> + Send;
    /// `None` before the monitor's first beat.
    fn state(
        &self,
        id: &MonitorId,
    ) -> impl Future<Output = valycheck_store::Result<Option<Health>>> + Send;
    /// Every monitor's health by name; one before its first beat is left out.
    fn states(
        &self,
    ) -> impl Future<Output = valycheck_store::Result<Vec<(MonitorId, Health)>>> + Send;
    fn set_state(
        &self,
        id: &MonitorId,
        health: Health,
    ) -> impl Future<Output = valycheck_store::Result<()>> + Send;
    /// Records `beat` and makes its health the monitor's current health.
    fn append_beat(&self, beat: &Beat) -> impl Future<Output = valycheck_store::Result<()>> + Send;
}

impl Repo for Store {
    fn monitors(&self) -> impl Future<Output = valycheck_store::Result<Vec<Monitor>>> + Send {
        Self::monitors(self)
    }

    fn monitor(
        &self,
        id: &MonitorId,
    ) -> impl Future<Output = valycheck_store::Result<Option<Monitor>>> + Send {
        Self::monitor(self, id)
    }

    fn state(
        &self,
        id: &MonitorId,
    ) -> impl Future<Output = valycheck_store::Result<Option<Health>>> + Send {
        Self::state(self, id)
    }

    fn states(
        &self,
    ) -> impl Future<Output = valycheck_store::Result<Vec<(MonitorId, Health)>>> + Send {
        Self::states(self)
    }

    fn set_state(
        &self,
        id: &MonitorId,
        health: Health,
    ) -> impl Future<Output = valycheck_store::Result<()>> + Send {
        Self::set_state(self, id, health)
    }

    fn append_beat(&self, beat: &Beat) -> impl Future<Output = valycheck_store::Result<()>> + Send {
        Self::append_beat(self, beat)
    }
}

/// A change to the set of running monitors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Start a monitor that is already stored; restarts it if it runs.
    Add(Monitor),
    /// Restart from the stored definition, or just stop if no longer stored.
    Restart(MonitorId),
    /// Stop, then store [`Health::Paused`]; written after the task ends so
    /// none of its beats can overwrite it.
    Pause(MonitorId),
    /// Store [`Health::Up`], then act as [`Command::Restart`]. Ordered with
    /// [`Command::Pause`], so an earlier queued pause cannot overwrite it.
    Resume(MonitorId),
    Remove(MonitorId),
}

/// A command waiting for the supervisor, and who learns once it is applied.
#[derive(Debug)]
struct Queued {
    command: Command,
    applied: oneshot::Sender<()>,
}

#[derive(Debug)]
pub struct Applied(oneshot::Receiver<()>);

impl Applied {
    /// Waits until applied: for [`Command::Remove`] and [`Command::Pause`],
    /// until the monitor's task has stopped.
    ///
    /// # Errors
    /// [`Stopped`] when the scheduler stopped first.
    pub async fn wait(self) -> Result<(), Stopped> {
        self.0.await.map_err(|_| Stopped)
    }
}

/// The cloneable side of the scheduler: send commands, subscribe to events.
#[derive(Debug, Clone)]
pub struct Handle {
    commands: mpsc::Sender<Queued>,
    events: broadcast::Sender<Event>,
    pushes: Arc<Pushes>,
}

impl Handle {
    /// Queues `command`; wait on the returned [`Applied`] for it to be applied.
    ///
    /// # Errors
    /// [`Stopped`] when the scheduler has stopped.
    pub async fn send(&self, command: Command) -> Result<Applied, Stopped> {
        let (applied, done) = oneshot::channel();
        self.commands.send(Queued { command, applied }).await.map_err(|_| Stopped)?;
        Ok(Applied(done))
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    /// The event broadcast, for consumers that subscribe on their own.
    pub fn events(&self) -> broadcast::Sender<Event> {
        self.events.clone()
    }

    pub fn pushes(&self) -> Arc<Pushes> {
        Arc::clone(&self.pushes)
    }
}

/// Running push monitors' inboxes; a paused one keeps its inbox unread, so
/// its reports are dropped.
#[derive(Default)]
pub struct Pushes {
    inboxes: Mutex<HashMap<MonitorId, Inbox>>,
}

struct Inbox {
    check: PushCheck,
    sender: mpsc::Sender<Outcome>,
}

impl std::fmt::Debug for Pushes {
    /// Leaves the tokens out.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let open = self.lock().len();
        f.debug_struct("Pushes").field("open", &open).finish_non_exhaustive()
    }
}

impl Pushes {
    #[allow(
        clippy::expect_used,
        reason = "a poisoned lock means a holder panicked mid-change: fail loudly, never read past it"
    )]
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<MonitorId, Inbox>> {
        self.inboxes.lock().expect("push inboxes lock poisoned")
    }

    fn open(&self, monitor: &Monitor, check: PushCheck) -> PushInbox {
        let (sender, receiver) = mpsc::channel(PUSH_CAPACITY);
        let window = check.window(monitor.interval());
        self.lock().insert(monitor.id.clone(), Inbox { check, sender });
        PushInbox { receiver, window }
    }

    fn close(&self, id: &MonitorId) {
        self.lock().remove(id);
    }
}

struct PushInbox {
    receiver: mpsc::Receiver<Outcome>,
    window: Interval,
}

impl PushSink for Pushes {
    /// Delivers to every inbox `token` matches, checking all without stopping early.
    fn push(&self, token: &str, outcome: Outcome) -> Result<(), UnknownToken> {
        let mut found = false;
        for (id, inbox) in self.lock().iter() {
            if inbox.check.accepts(token) {
                found = true;
                if inbox.sender.try_send(outcome.clone()).is_err() {
                    tracing::debug!(monitor = %id, "push dropped: the monitor is not reading");
                }
            }
        }
        if found { Ok(()) } else { Err(UnknownToken) }
    }
}

/// The scheduler has stopped and takes no more commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stopped;

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the scheduler has stopped")
    }
}

impl std::error::Error for Stopped {}

/// Logs every transition and every lag gap until `shutdown` or the scheduler stops.
pub async fn log_transitions(mut events: broadcast::Receiver<Event>, shutdown: CancellationToken) {
    loop {
        let event = tokio::select! {
            () = shutdown.cancelled() => return,
            event = events.recv() => event,
        };
        match event {
            Ok(Event::Transition { monitor, transition }) => tracing::info!(
                monitor = %monitor,
                from = ?transition.from,
                to = ?transition.to,
                "health changed"
            ),
            Ok(_) => {}
            Err(broadcast::error::RecvError::Lagged(missed)) => {
                tracing::warn!(missed, "the transition log fell behind: events not logged");
            }
            Err(broadcast::error::RecvError::Closed) => return,
        }
    }
}

struct Shared<S, R> {
    repo: S,
    runner: R,
    events: broadcast::Sender<Event>,
    metrics: Metrics,
    pushes: Arc<Pushes>,
    maintenance: watch::Receiver<Windows>,
    clock: Clock,
}

struct Running {
    /// The monitor it runs, as it was started.
    monitor: Monitor,
    task: task::Id,
    cancel: CancellationToken,
    /// Resolves (with an error) once the task has ended and dropped its sender.
    done: oneshot::Receiver<()>,
}

pub struct Scheduler<S, R> {
    shared: Arc<Shared<S, R>>,
    commands: mpsc::Receiver<Queued>,
    shutdown: CancellationToken,
    tasks: JoinSet<()>,
    running: HashMap<MonitorId, Running>,
}

impl<S, R> std::fmt::Debug for Scheduler<S, R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scheduler").field("running", &self.running.len()).finish_non_exhaustive()
    }
}

impl<S: Repo, R: Runner> Scheduler<S, R> {
    /// A scheduler that stops when `shutdown` is cancelled, and its handle.
    pub fn new(repo: S, runner: R, shutdown: CancellationToken) -> (Self, Handle) {
        let (commands_tx, commands) = mpsc::channel(COMMAND_CAPACITY);
        let (events, _) = broadcast::channel(EVENT_CAPACITY);
        let pushes = Arc::new(Pushes::default());
        let handle =
            Handle { commands: commands_tx, events: events.clone(), pushes: Arc::clone(&pushes) };
        let maintenance = watch::channel(Windows::default()).1;
        let shared = Arc::new(Shared {
            repo,
            runner,
            events,
            metrics: Metrics::default(),
            pushes,
            maintenance,
            clock: Clock::system(),
        });
        let scheduler =
            Self { shared, commands, shutdown, tasks: JoinSet::new(), running: HashMap::new() };
        (scheduler, handle)
    }

    #[must_use]
    pub fn with_metrics(mut self, metrics: Metrics) -> Self {
        // Only `run` shares `shared` with monitor tasks, and it consumes
        // `self`, so here it is never shared yet.
        if let Some(shared) = Arc::get_mut(&mut self.shared) {
            shared.metrics = metrics;
        }
        self
    }

    /// Puts monitors covered by `maintenance` into [`Health::Maintenance`],
    /// where beats emit no transition and so alert nobody.
    #[must_use]
    pub fn with_maintenance(mut self, maintenance: watch::Receiver<Windows>) -> Self {
        if let Some(shared) = Arc::get_mut(&mut self.shared) {
            shared.maintenance = maintenance;
        }
        self
    }

    #[must_use]
    pub fn with_clock(mut self, clock: Clock) -> Self {
        if let Some(shared) = Arc::get_mut(&mut self.shared) {
            shared.clock = clock;
        }
        self
    }

    /// Runs every stored monitor until shutdown, then waits for all tasks to end.
    ///
    /// # Errors
    /// When the stored monitors cannot be loaded at start; nothing is started.
    pub async fn run(mut self) -> valycheck_store::Result<()> {
        for monitor in self.shared.repo.monitors().await? {
            self.start(monitor).await;
        }
        loop {
            tokio::select! {
                () = self.shutdown.cancelled() => break,
                Some(Queued { command, applied }) = self.commands.recv() => {
                    self.apply(command).await;
                    // Nobody waiting is not an error: most senders only queue.
                    let _ = applied.send(());
                }
                Some(Err(e)) = self.tasks.join_next() => self.failed(&e).await,
            }
        }
        // Every monitor's token is a child of `shutdown`, so all are cancelled.
        while self.tasks.join_next().await.is_some() {}
        Ok(())
    }

    async fn apply(&mut self, command: Command) {
        match command {
            Command::Add(monitor) => self.start(monitor).await,
            Command::Restart(id) => match self.shared.repo.monitor(&id).await {
                Ok(Some(monitor)) => self.start(monitor).await,
                Ok(None) => self.stop(&id).await,
                Err(e) => tracing::error!(monitor = %id, error = %e, "cannot restart"),
            },
            Command::Pause(id) => {
                self.stop(&id).await;
                pause(&self.shared.repo, &id).await;
            }
            Command::Resume(id) => match self.shared.repo.monitor(&id).await {
                Ok(Some(monitor)) => {
                    if let Err(e) = self.shared.repo.set_state(&id, Health::Up).await {
                        tracing::error!(monitor = %id, error = %e, "cannot resume monitor");
                    }
                    self.start(monitor).await;
                }
                Ok(None) => self.stop(&id).await,
                Err(e) => tracing::error!(monitor = %id, error = %e, "cannot resume"),
            },
            Command::Remove(id) => self.stop(&id).await,
        }
    }

    async fn start(&mut self, monitor: Monitor) {
        self.start_after(monitor, Duration::ZERO).await;
    }

    /// As [`Self::start`], once `delay` has passed.
    async fn start_after(&mut self, monitor: Monitor, delay: Duration) {
        self.stop(&monitor.id).await;
        let cancel = self.shutdown.child_token();
        let (done_tx, done) = oneshot::channel();
        let inbox = match &monitor.check {
            Check::Push(push) => Some(self.shared.pushes.open(&monitor, push.clone())),
            _ => None,
        };
        let shared = Arc::clone(&self.shared);
        let (task_monitor, task_cancel) = (monitor.clone(), cancel.clone());
        let task = self.tasks.spawn(async move {
            let _done = done_tx;
            if !delay.is_zero() {
                tokio::select! {
                    () = task_cancel.cancelled() => return,
                    () = tokio::time::sleep(delay) => {}
                }
            }
            watch(&shared, &task_monitor, inbox, &task_cancel).await;
        });
        let running = Running { monitor, task: task.id(), cancel, done };
        self.running.insert(running.monitor.id.clone(), running);
    }

    /// Logs a failed task and restarts its monitor after [`RESTART_BACKOFF`];
    /// a task already replaced or stopped is only logged.
    async fn failed(&mut self, error: &JoinError) {
        let (panic, cancelled) = (error.is_panic(), error.is_cancelled());
        let Some(running) = self.running.values().find(|r| r.task == error.id()) else {
            tracing::error!(panic, cancelled, error = %error, "a stopped monitor task failed");
            return;
        };
        let monitor = running.monitor.clone();
        tracing::error!(
            monitor = %monitor.id,
            panic,
            cancelled,
            backoff = ?RESTART_BACKOFF,
            error = %error,
            "monitor task failed, restarting it after the backoff"
        );
        self.start_after(monitor, RESTART_BACKOFF).await;
    }

    /// Stops the task running `id`, if any, and waits for it to finish, so
    /// a beat it was storing lands before a new task restores the health.
    async fn stop(&mut self, id: &MonitorId) {
        self.shared.pushes.close(id);
        if let Some(running) = self.running.remove(id) {
            running.cancel.cancel();
            let _ = running.done.await;
        }
    }
}

/// One monitor's life: restore its health, then check or await pushes until `cancel`.
async fn watch<S: Repo, R: Runner>(
    shared: &Shared<S, R>,
    monitor: &Monitor,
    inbox: Option<PushInbox>,
    cancel: &CancellationToken,
) {
    // Cancelled while it read the health: nothing ran, nothing is published.
    let Some(health) = restore(&shared.repo, &monitor.id, cancel).await else {
        return;
    };
    shared.publish(Event::State { monitor: monitor.id.clone(), health });
    if health == Health::Paused {
        cancel.cancelled().await;
        return;
    }
    // The supervisor opens an inbox for every push monitor and only for them.
    match inbox {
        Some(inbox) => await_pushes(shared, monitor, health, inbox, cancel).await,
        None => run_checks(shared, monitor, health, cancel).await,
    }
}

/// Records every push from `inbox`, and a failure whenever the window
/// passes without one, until `cancel`.
async fn await_pushes<S: Repo, R: Runner>(
    shared: &Shared<S, R>,
    monitor: &Monitor,
    mut health: Health,
    inbox: PushInbox,
    cancel: &CancellationToken,
) {
    let PushInbox { mut receiver, window } = inbox;
    loop {
        let outcome = tokio::select! {
            () = cancel.cancelled() => return,
            pushed = receiver.recv() => match pushed {
                Some(outcome) => outcome,
                // The inbox closes only as the supervisor stops the task.
                None => return cancel.cancelled().await,
            },
            () = tokio::time::sleep(window.as_duration()) => missed(window),
        };
        health = shared.record(monitor, health, outcome).await;
    }
}

fn missed(window: Interval) -> Outcome {
    let reason = format!("no push within {window}");
    Outcome { verdict: Verdict::Down { reason }, latency: None, cert_expires_at: None }
}

async fn run_checks<S: Repo, R: Runner>(
    shared: &Shared<S, R>,
    monitor: &Monitor,
    mut health: Health,
    cancel: &CancellationToken,
) {
    let mut ticks = ticks(monitor);
    loop {
        let outcome = tokio::select! {
            () = cancel.cancelled() => return,
            outcome = next_outcome(&mut ticks, shared, &monitor.check) => outcome,
        };
        health = shared.record(monitor, health, outcome).await;
    }
}

/// Waits for the next tick and runs the check, recording lag and duration.
async fn next_outcome<S: Repo, R: Runner>(
    ticks: &mut Ticks,
    shared: &Shared<S, R>,
    check: &Check,
) -> Outcome {
    let due = ticks.tick().await;
    let started = Instant::now();
    shared.metrics.observe_scheduler_lag(started.saturating_duration_since(due));
    let outcome = shared.runner.run(check).await;
    shared.metrics.observe_check(check, started.elapsed());
    outcome
}

/// The stored health, or Up for a new monitor; `None` once `cancel` fires.
/// Retries rather than assume a state: the first beat would store it over
/// the real one, e.g. resuming a paused monitor.
async fn restore<S: Repo>(repo: &S, id: &MonitorId, cancel: &CancellationToken) -> Option<Health> {
    let mut backoff = RESTORE_BACKOFF;
    loop {
        tokio::select! {
            () = cancel.cancelled() => return None,
            read = repo.state(id) => match read {
                Ok(health) => return Some(health.unwrap_or(Health::Up)),
                Err(e) => tracing::error!(
                    monitor = %id,
                    error = %e,
                    backoff = ?backoff,
                    "cannot restore health, reading it again after the backoff"
                ),
            },
        }
        tokio::select! {
            () = cancel.cancelled() => return None,
            () = tokio::time::sleep(backoff) => {}
        }
        backoff = backoff.saturating_mul(2).min(RESTART_BACKOFF);
    }
}

impl<S: Repo, R: Runner> Shared<S, R> {
    /// Steps `prev` by `outcome`, stores and publishes the beat and any transition.
    async fn record(&self, monitor: &Monitor, prev: Health, outcome: Outcome) -> Health {
        let at = self.clock.now();
        let prev = self.maintain(monitor, prev, at);
        let (health, transition) = step(prev, &outcome, monitor.retries, at);
        let beat = Beat { monitor: monitor.id.clone(), at, outcome, health };
        let started = Instant::now();
        let stored = self.repo.append_beat(&beat).await;
        self.metrics.observe_store_query("append_beat", started.elapsed());
        if let Err(e) = stored {
            tracing::error!(monitor = %monitor.id, error = %e, "cannot store beat");
        }
        self.publish(Event::Beat(beat));
        if let Some(transition) = transition {
            self.publish(Event::Transition { monitor: monitor.id.clone(), transition });
        }
        health
    }
}

impl<S, R> Shared<S, R> {
    /// `prev` as the maintenance windows have it at `at`. A change is published
    /// as a State event, so entering maintenance resolves the open alert.
    fn maintain(&self, monitor: &Monitor, prev: Health, at: Timestamp) -> Health {
        let covered = {
            let windows = self.maintenance.borrow();
            !windows.is_empty() && windows.covering(&alert_labels(monitor), at).is_some()
        };
        let next = match (prev, covered) {
            (Health::Paused, _) => prev,
            (_, true) => Health::Maintenance,
            (Health::Maintenance, false) => Health::Up,
            (_, false) => prev,
        };
        if next != prev {
            if covered {
                tracing::info!(monitor = %monitor.id, "entering maintenance");
            } else {
                tracing::info!(monitor = %monitor.id, "leaving maintenance");
            }
            self.publish(Event::State { monitor: monitor.id.clone(), health: next });
        }
        next
    }

    fn publish(&self, event: Event) {
        // No subscriber is not an error: nobody is watching yet.
        let _ = self.events.send(event);
    }
}

/// The monitor's ticks: every interval, the first after a random part of one.
fn ticks(monitor: &Monitor) -> Ticks {
    let period = monitor.interval().as_duration();
    let delay = jitter(period, RandomState::new().hash_one(&monitor.id));
    let now = Instant::now();
    let start = now.checked_add(delay).unwrap_or(now);
    let mut ticks = tokio::time::interval_at(start, period);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    ticks
}

/// A delay in `[0, period)` picked by `seed`, in steps of 1/1024 of `period`.
fn jitter(period: Duration, seed: u64) -> Duration {
    const STEPS: u32 = 1024;
    let step = u32::try_from(seed & u64::from(STEPS - 1)).unwrap_or(0);
    period.checked_div(STEPS).unwrap_or_default().saturating_mul(step)
}

/// Makes the store's file monitors match `file` before the scheduler starts;
/// one that cannot be stored is put back in `file` for the next reload.
///
/// # Errors
/// When the stored monitors or their health cannot be read.
pub async fn sync_at_startup(store: &Store, file: &mut FileConfig) -> valycheck_store::Result<()> {
    let (monitors, states) = tokio::try_join!(store.monitors(), store.states())?;
    let paused = stored(states, Health::Paused);
    let active: Vec<Monitor> = monitors
        .into_iter()
        .filter(|monitor| !(monitor.source == Source::File && paused.contains(&monitor.id)))
        .collect();
    let Synced { commands, skipped } =
        sync_file_monitors(store, config::diff(&active, &file.monitors)).await;
    unapply(&mut file.monitors, &active, &skipped);
    // Nothing runs yet, so the commands are dropped, except pauses: stored
    // here as the scheduler would on `Command::Pause`.
    for command in commands {
        if let Command::Pause(id) = command {
            pause(store, &id).await;
        }
    }
    Ok(())
}

/// What [`sync_file_monitors`] did.
#[derive(Debug, Default)]
pub struct Synced {
    pub commands: Vec<Command>,
    /// Added or changed monitors that could not be stored, so got no command.
    pub skipped: Vec<MonitorId>,
}

/// Reverts each of `skipped` in `monitors` to `before`, so the next diff
/// finds it again.
fn unapply(monitors: &mut Vec<Monitor>, before: &[Monitor], skipped: &[MonitorId]) {
    for id in skipped {
        match before.iter().find(|m| &m.id == id) {
            Some(old) => {
                if let Some(slot) = monitors.iter_mut().find(|m| &m.id == id) {
                    slot.clone_from(old);
                }
            }
            None => monitors.retain(|m| &m.id != id),
        }
    }
}

/// Makes the store's file monitors match `diff`; returns the scheduler's commands.
///
/// A removed monitor is paused, keeping its history, and revived under the
/// same id when it returns.
pub async fn sync_file_monitors(store: &Store, diff: Diff) -> Synced {
    let Diff { added, changed, removed } = diff;
    let mut commands = Vec::new();
    let mut skipped = Vec::new();
    if !added.is_empty() {
        // One read for all: each only needs to know whether it is stored paused.
        match store.states().await {
            Ok(states) => {
                let paused = stored(states, Health::Paused);
                for monitor in added {
                    if let Err(e) = store.upsert_file_monitor(&monitor).await {
                        tracing::error!(monitor = %monitor.id, error = %e, "cannot add file monitor");
                        skipped.push(monitor.id);
                        continue;
                    }
                    // One paused by leaving the file restarts from Up; others keep their health.
                    if paused.contains(&monitor.id)
                        && let Err(e) = store.set_state(&monitor.id, Health::Up).await
                    {
                        tracing::error!(monitor = %monitor.id, error = %e, "cannot resume file monitor");
                        skipped.push(monitor.id);
                        continue;
                    }
                    commands.push(Command::Add(monitor));
                }
            }
            // Started paused, a monitor back in the file would never be
            // checked: none is added until its health can be read.
            Err(e) => {
                tracing::error!(error = %e, "cannot read the monitors' health; no file monitor added");
                skipped.extend(added.into_iter().map(|monitor| monitor.id));
            }
        }
    }
    for monitor in changed {
        match store.upsert_file_monitor(&monitor).await {
            Ok(()) => commands.push(Command::Restart(monitor.id)),
            Err(e) => {
                tracing::error!(monitor = %monitor.id, error = %e, "cannot update file monitor");
                skipped.push(monitor.id);
            }
        }
    }
    commands.extend(removed.into_iter().map(Command::Pause));
    Synced { commands, skipped }
}

fn stored(states: Vec<(MonitorId, Health)>, health: Health) -> HashSet<MonitorId> {
    states.into_iter().filter_map(|(id, stored)| (stored == health).then_some(id)).collect()
}

async fn pause<S: Repo>(repo: &S, id: &MonitorId) {
    if let Err(e) = repo.set_state(id, Health::Paused).await {
        tracing::error!(monitor = %id, error = %e, "cannot pause monitor");
    }
}

/// Reloads `valycheck.toml` from `path` into `current` and applies what changed.
///
/// `current` keeps only what was applied, so the next reload retries the rest.
pub async fn reload(
    current: &mut FileConfig,
    path: &Path,
    store: &Store,
    handle: &Handle,
) -> Reloaded {
    let before = current.monitors.clone();
    let diff = match config::reload(current, path).await {
        Ok(diff) => diff,
        Err(e) => {
            tracing::error!(error = %e, "reload failed, keeping the running config");
            return Reloaded::default();
        }
    };
    if diff.is_empty() {
        tracing::info!(path = %path.display(), "reloaded: no monitor changed");
        return Reloaded::default();
    }
    tracing::info!(
        path = %path.display(),
        added = diff.added.len(),
        changed = diff.changed.len(),
        removed = diff.removed.len(),
        "reloaded"
    );
    let Synced { commands, skipped } = sync_file_monitors(store, diff).await;
    if !skipped.is_empty() {
        tracing::warn!(
            monitors = ?skipped,
            "file monitors not applied; the next reload tries them again"
        );
        unapply(&mut current.monitors, &before, &skipped);
    }
    let mut applied = Vec::with_capacity(commands.len());
    for command in commands {
        let Ok(queued) = handle.send(command).await else {
            tracing::warn!("scheduler stopped; reload not applied to it");
            current.monitors = before;
            break;
        };
        applied.push(queued);
    }
    Reloaded { applied }
}

#[derive(Debug, Default)]
pub struct Reloaded {
    applied: Vec<Applied>,
}

impl Reloaded {
    /// Waits until the scheduler has applied every command or stopped: a removed
    /// monitor then has no task running.
    pub async fn applied(self) {
        for queued in self.applied {
            if queued.wait().await.is_err() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests;
