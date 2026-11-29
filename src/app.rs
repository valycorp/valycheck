//! The running monitor: store, scheduler, web server and upkeep job, wired
//! together and stopped together.
//!
//! [`run`] opens the store, syncs the file monitors into it, binds the
//! listener, then starts the scheduler, the web server over it, the
//! transition log, the rollup and retention job, and the SIGHUP reloader. It
//! returns after SIGINT or SIGTERM, or when the web server fails, once every
//! part has stopped.

use std::{error::Error, path::PathBuf, sync::Arc};

use tokio::{
    net::TcpListener,
    signal::unix::{Signal, SignalKind, signal},
};
use tokio_util::sync::CancellationToken;
use valycheck_store::Store;
use valycheck_web::{AppState, AuthConfig, Metrics};

use crate::{
    config::{FileConfig, Settings},
    jobs,
    scheduler::{self, Checks, Handle, Scheduler},
};

/// The database file, inside the data directory.
pub const DB_FILE: &str = "valycheck.db";

/// Runs valycheck until SIGINT or SIGTERM.
///
/// # Errors
///
/// When the store cannot be opened or synced, a signal handler or the
/// listener cannot be set up, or the web server fails.
#[tokio::main]
pub async fn run(settings: Settings, file: FileConfig) -> Result<(), Box<dyn Error>> {
    std::fs::create_dir_all(&settings.data_dir)?;
    let store = Store::open(&settings.data_dir.join(DB_FILE)).await?;
    scheduler::sync_at_startup(&store, &file).await?;

    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;
    let hangup = signal(SignalKind::hangup())?;
    let listener = TcpListener::bind(settings.listen).await?;
    tracing::info!("listening on http://{}", listener.local_addr()?);

    let shutdown = CancellationToken::new();
    let metrics = Metrics::default();
    let (scheduler, handle) = Scheduler::new(store.clone(), Checks, shutdown.clone());
    let scheduler = scheduler.with_metrics(metrics.clone());
    let state = web_state(&settings, &file, store.clone(), &handle, metrics.clone());

    tokio::spawn(scheduler::log_transitions(handle.subscribe()));
    let supervisor = tokio::spawn(scheduler.run());
    let retention = settings.retention.as_duration();
    let upkeep = tokio::spawn(jobs::upkeep(store.clone(), retention, metrics, shutdown.clone()));
    crate::backup::spawn(&settings, &store, &shutdown);
    let reloader = Reloader { path: settings.config, current: file, store: store.clone(), handle };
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
    store.close().await;
    served?.map_err(|e| format!("web server failed: {e}"))?;
    Ok(())
}

/// The web server's state: the scheduler's events, push inboxes and commands,
/// the metrics it records into, the settings that shape the web, and the
/// status pages from the config file.
fn web_state(
    settings: &Settings,
    file: &FileConfig,
    store: Store,
    handle: &Handle,
    metrics: Metrics,
) -> AppState {
    let auth = AuthConfig { secure_cookie: settings.secure_cookie };
    let mut state = AppState::new(store, auth)
        .with_metrics(metrics)
        .with_events(handle.events())
        .with_push(handle.pushes())
        .with_monitor_control(Arc::new(handle.clone()))
        .with_status_pages(file.status_pages.clone());
    if let Some(base_url) = &settings.base_url {
        state = state.with_base_url(base_url);
    }
    if let Some(token) = &settings.metrics_token {
        state = state.with_metrics_token(token.expose());
    }
    state
}

/// What a SIGHUP reloads: the config file into the running config.
struct Reloader {
    path: Option<PathBuf>,
    current: FileConfig,
    store: Store,
    handle: Handle,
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
                scheduler::reload(&mut self.current, path, &self.store, &self.handle).await;
            } else {
                tracing::warn!("SIGHUP: no config file to reload");
            }
        }
    }
}
