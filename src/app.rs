//! The running monitor: store, scheduler, alerting, web server and upkeep
//! job, wired together and stopped together.
//!
//! [`run`] opens the store, syncs the file monitors into it, loads the
//! maintenance windows, builds the receivers, binds the listener, then
//! starts the alert dispatcher, the
//! scheduler with its transitions forwarded to the dispatcher, the web server
//! over both, the transition log, the rollup and retention job, and the
//! SIGHUP reloader. It returns after SIGINT or SIGTERM, or when the web
//! server fails, once every part has stopped.

mod alerting;

use std::{error::Error, path::PathBuf, sync::Arc};

use tokio::{
    net::TcpListener,
    signal::unix::{Signal, SignalKind, signal},
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;
use valycheck_store::{Database, Store};
use valycheck_web::{AppState, AuthConfig, Metrics};

use self::alerting::Alerts;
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
/// signal handler or the listener cannot be set up, or the web server fails.
#[tokio::main]
pub async fn run(settings: Settings, file: FileConfig) -> Result<(), Box<dyn Error>> {
    crate::backup::check(&settings)?;
    let store = open_store(&settings).await?;
    tracing::info!("store: {}", settings.database());
    scheduler::sync_at_startup(&store, &file).await?;

    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;
    let hangup = signal(SignalKind::hangup())?;
    let listener = TcpListener::bind(settings.listen).await?;
    tracing::info!("listening on http://{}", listener.local_addr()?);

    let shutdown = CancellationToken::new();
    let Parts { metrics, maintenance, alerts, dispatcher, scheduler, handle, state } =
        Parts::build(&settings, &file, &store, &shutdown).await?;

    tokio::spawn(scheduler::log_transitions(handle.subscribe()));
    let events = handle.subscribe();
    let forwarder =
        tokio::spawn(alerting::forward(events, store.clone(), alerts.handle(), shutdown.clone()));
    let supervisor = tokio::spawn(scheduler.run());
    let retention = settings.retention.as_duration();
    let upkeep = tokio::spawn(jobs::upkeep(store.clone(), retention, metrics, shutdown.clone()));
    crate::backup::spawn(&settings, &store, &shutdown);
    let reloader = Reloader {
        path: settings.config,
        current: file,
        store: store.clone(),
        handle,
        alerts,
        maintenance,
    };
    let reloader = tokio::spawn(reloader.run(hangup, shutdown.clone()));
    let mut web = tokio::spawn(valycheck_web::serve(listener, state, shutdown.clone()));
    tracing::info!("valycheck started");

    let stopped = tokio::select! {
        _ = interrupt.recv() => { tracing::info!("SIGINT: shutting down"); None }
        _ = terminate.recv() => { tracing::info!("SIGTERM: shutting down"); None }
        served = &mut web => Some(served),
    };
    shutdown.cancel();
    let served = match stopped {
        Some(served) => served,
        None => web.await,
    };
    supervisor.await?;
    reloader.await?;
    upkeep.await?;
    forwarder.await?;
    dispatcher.await?;
    store.close().await;
    served?.map_err(|e| format!("web server failed: {e}"))?;
    Ok(())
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
        std::fs::create_dir_all(&settings.data_dir)?;
    }
    Ok(Store::connect(&database).await?)
}

/// What [`run`] builds before it starts the tasks around them.
struct Parts {
    metrics: Metrics,
    maintenance: Maintenance,
    alerts: Alerts,
    /// The dispatcher's task, already running.
    dispatcher: JoinHandle<()>,
    scheduler: Scheduler<Store, Checks>,
    handle: Handle,
    state: AppState,
}

impl Parts {
    /// The shared metrics, the maintenance windows, alerting (its dispatcher
    /// spawned), the scheduler and the web server's state, all stopping on
    /// `shutdown`.
    async fn build(
        settings: &Settings,
        file: &FileConfig,
        store: &Store,
        shutdown: &CancellationToken,
    ) -> Result<Self, String> {
        let metrics = Metrics::default();
        let base_url = settings.base_url.clone().unwrap_or_default();
        let maintenance = Maintenance::start(store.clone(), file.maintenance.clone()).await;
        let (alerts, dispatcher) = Alerts::start(
            file,
            store.clone(),
            metrics.clone(),
            &base_url,
            maintenance.subscribe(),
            shutdown.clone(),
        )?;
        let (scheduler, handle) = Scheduler::new(store.clone(), Checks, shutdown.clone());
        let scheduler =
            scheduler.with_metrics(metrics.clone()).with_maintenance(maintenance.subscribe());
        let control = Control::new(handle.clone(), alerts.handle());
        let state = web_state(settings, file, store.clone(), control, metrics.clone());
        let state = alerts.wire_web(state).with_maintenance(Arc::new(maintenance.clone()));
        Ok(Self { metrics, maintenance, alerts, dispatcher, scheduler, handle, state })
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
        .with_status_pages(file.status_pages.clone());
    if let Some(base_url) = &settings.base_url {
        state = state.with_base_url(base_url);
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
