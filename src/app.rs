//! The running monitor: store, scheduler, alerting, web server and upkeep
//! job, wired together and stopped together.
//!
//! [`run`] opens the store, syncs the file monitors into it, loads the
//! maintenance windows, builds the receivers, binds the listener, then
//! starts the alert dispatcher, the
//! scheduler with its transitions forwarded to the dispatcher, the web server
//! over both, the transition log, the rollup and retention job, and the
//! SIGHUP reloader, each a supervised task (see [`tasks`]). It returns
//! after SIGINT or SIGTERM, or with an error as soon as any task ends on its
//! own, once every part has stopped or the drain deadline has passed.

mod alerting;
mod tasks;

use std::{error::Error, path::PathBuf, sync::Arc};

use tokio::{
    net::TcpListener,
    signal::unix::{Signal, SignalKind, signal},
};
use tokio_util::sync::CancellationToken;
use valycheck_notify::Clock;
use valycheck_store::{Database, Store};
use valycheck_web::{AppState, AuthConfig, Metrics};

use self::{
    alerting::{Alerts, Wiring},
    tasks::{DRAIN_DEADLINE, Outcome, Tasks},
};
use crate::{
    config::{self, FileConfig, Settings},
    control::Control,
    jobs,
    maintenance::Maintenance,
    scheduler::{self, Checks, Handle, Scheduler},
};

/// The database file, inside the data directory.
pub const DB_FILE: &str = "valycheck.db";

/// Runs valycheck until SIGINT or SIGTERM.
///
/// # Errors
///
/// When the store cannot be opened or synced, the mailer cannot be built, a
/// signal handler or the listener cannot be set up, or a background task
/// (the web server, scheduler, alerting, upkeep, backups or reloader) ends
/// or fails on its own.
#[tokio::main]
pub async fn run(settings: Settings, file: FileConfig) -> Result<(), Box<dyn Error>> {
    let store = open_store(&settings).await?;
    tracing::info!("store: {}", settings.database());
    scheduler::sync_at_startup(&store, &file).await?;

    let mut signals = Signals {
        interrupt: signal(SignalKind::interrupt())?,
        terminate: signal(SignalKind::terminate())?,
    };
    let hangup = signal(SignalKind::hangup())?;
    let listener = TcpListener::bind(settings.listen).await?;
    tracing::info!("listening on http://{}", listener.local_addr()?);

    let shutdown = CancellationToken::new();
    let mut tasks = Tasks::default();
    let Parts { metrics, maintenance, alerts, scheduler, handle, state } =
        Parts::build(&settings, &file, &store, &shutdown, &mut tasks).await?;

    let transitions = scheduler::log_transitions(handle.subscribe(), shutdown.clone());
    tasks.spawn_job("transition log", transitions);
    let events = handle.subscribe();
    tasks.spawn_job("alert forwarder", alerts.forward(events, store.clone(), shutdown.clone()));
    tasks.spawn_job("scheduler", scheduler.run());
    let retention = settings.retention.as_duration();
    let upkeep = jobs::upkeep(store.clone(), retention, metrics, shutdown.clone());
    tasks.spawn_job("upkeep", upkeep);
    if let Some(backups) = crate::backup::job(&settings, &store, &shutdown) {
        tasks.spawn_job("scheduled backups", backups);
    }
    let reloader = Reloader {
        path: settings.config,
        current: file,
        store: store.clone(),
        handle,
        alerts,
        maintenance,
    };
    tasks.spawn_job("reloader", reloader.run(hangup, shutdown.clone()));
    let web = valycheck_web::serve(listener, state, shutdown.clone());
    tasks.spawn("web server", async move { web.await.map_err(|e| e.to_string()) });
    tracing::info!("valycheck started");

    let stopped = stop(&mut tasks, &mut signals, &shutdown).await;
    store.close().await;
    Ok(stopped?)
}

/// SIGINT and SIGTERM, registered for the whole run so that one arriving
/// during the drain is seen too.
struct Signals {
    interrupt: Signal,
    terminate: Signal,
}

impl Signals {
    /// The next SIGINT or SIGTERM, by name.
    async fn next(&mut self) -> &'static str {
        tokio::select! {
            _ = self.interrupt.recv() => "SIGINT",
            _ = self.terminate.recv() => "SIGTERM",
        }
    }
}

/// Waits for SIGINT, SIGTERM or a task ending on its own, then cancels
/// `shutdown` and joins every task. The drain is cut short by a second
/// signal or by [`DRAIN_DEADLINE`], when the tasks still running are
/// aborted. Returns why a task ended on its own, else the first failure
/// the drain met.
async fn stop(tasks: &mut Tasks, signals: &mut Signals, shutdown: &CancellationToken) -> Outcome {
    let early = tokio::select! {
        signal = signals.next() => {
            tracing::info!("{signal}: shutting down");
            None
        }
        ended = tasks.first_ended() => {
            tracing::error!("{ended}: shutting down");
            Some(ended)
        }
    };
    shutdown.cancel();
    let drained = tokio::select! {
        drained = tokio::time::timeout(DRAIN_DEADLINE, tasks.drain()) => {
            let drained = drained.ok();
            if drained.is_none() {
                tracing::warn!("still stopping after {DRAIN_DEADLINE:?}: aborting the rest");
            }
            drained
        }
        signal = signals.next() => {
            tracing::warn!("{signal} again: aborting the rest");
            None
        }
    };
    if drained.is_none() {
        tasks.abort().await;
    }
    early.map_or_else(|| drained.unwrap_or(Ok(())), Err)
}

/// Opens the store `settings` name, creating the data directory for a
/// SQLite file first.
///
/// # Errors
///
/// When the directory cannot be created or the store cannot be opened.
pub async fn open_store(settings: &Settings) -> Result<Store, Box<dyn Error>> {
    let database = settings.database();
    if let Database::Sqlite(_) = &database {
        tokio::fs::create_dir_all(&settings.data_dir).await?;
    }
    Ok(Store::connect(&database).await?)
}

/// What [`run`] builds before it starts the tasks around them.
struct Parts {
    metrics: Metrics,
    maintenance: Maintenance,
    alerts: Alerts,
    scheduler: Scheduler<Store, Checks>,
    handle: Handle,
    state: AppState,
}

impl Parts {
    /// The shared metrics, the maintenance windows, alerting (its dispatcher
    /// started in `tasks`), the scheduler and the web server's state, all
    /// stopping on `shutdown` and timed by one clock.
    async fn build(
        settings: &Settings,
        file: &FileConfig,
        store: &Store,
        shutdown: &CancellationToken,
        tasks: &mut Tasks,
    ) -> Result<Self, String> {
        let metrics = Metrics::default();
        let clock = Clock::system();
        let base_url = settings.base_url.as_ref().map_or_else(String::new, ToString::to_string);
        let maintenance = Maintenance::start(store.clone(), file.maintenance.clone()).await;
        let wiring = Wiring {
            store: store.clone(),
            metrics: metrics.clone(),
            clock,
            maintenance: maintenance.subscribe(),
            shutdown: shutdown.clone(),
        };
        let (alerts, dispatcher) = Alerts::start(file, &base_url, wiring)?;
        tasks.spawn_job("alert dispatcher", dispatcher);
        let (scheduler, handle) = Scheduler::new(store.clone(), Checks, shutdown.clone());
        let scheduler = scheduler
            .with_metrics(metrics.clone())
            .with_maintenance(maintenance.subscribe())
            .with_clock(clock);
        let control = Control::new(handle.clone(), alerts.handle(), clock);
        let state = web_state(settings, file, store.clone(), control, metrics.clone());
        let state = alerts.wire_web(state).with_maintenance(Arc::new(maintenance.clone()));
        Ok(Self { metrics, maintenance, alerts, scheduler, handle, state })
    }
}

/// The web server's state: the scheduler's events, push inboxes and, through
/// `control`, commands (a delete also resolving the monitor's alert), the
/// metrics it records into, the settings that shape the web, and the status
/// pages from the config file. Alerting adds its part through
/// [`Alerts::wire_web`].
fn web_state(
    settings: &Settings,
    file: &FileConfig,
    store: Store,
    control: Control,
    metrics: Metrics,
) -> AppState {
    let handle = control.scheduler();
    let auth = AuthConfig { secure_cookie: settings.secure_cookie };
    let mut state = AppState::new(store, auth)
        .with_metrics(metrics)
        .with_events(handle.events())
        .with_push(handle.pushes())
        .with_monitor_control(Arc::new(control))
        .with_status_pages(file.status_pages.clone())
        .with_trusted_proxies(settings.trusted_proxies.clone());
    if let Some(base_url) = &settings.base_url {
        state = state.with_base_url(base_url.clone());
    }
    if let Some(token) = &settings.metrics_token {
        state = state.with_metrics_token(token.expose());
    }
    state
}

/// What a SIGHUP reloads: the config file into the running config, its
/// monitors into the scheduler, its receivers and routes into alerting and
/// its maintenance windows into [`Maintenance`].
struct Reloader {
    path: Option<PathBuf>,
    current: FileConfig,
    store: Store,
    handle: Handle,
    alerts: Alerts,
    maintenance: Maintenance,
}

impl Reloader {
    /// Reloads on every `hangup` until `shutdown`.
    async fn run(mut self, mut hangup: Signal, shutdown: CancellationToken) {
        loop {
            tokio::select! {
                () = shutdown.cancelled() => return,
                _ = hangup.recv() => {}
            }
            if let Some(path) = &self.path {
                let before = self.current.monitors.clone();
                scheduler::reload(&mut self.current, path, &self.store, &self.handle).await;
                // Paused and stopped, they emit no event to resolve them by.
                let removed = config::diff(&before, &self.current.monitors).removed;
                self.alerts.resolve_removed(removed).await;
                self.alerts.reload(&self.current).await;
                self.maintenance.set_file(self.current.maintenance.clone()).await;
            } else {
                tracing::warn!("SIGHUP: no config file to reload");
            }
        }
    }
}
