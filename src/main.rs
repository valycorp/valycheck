//! valycheck: a self-hosted uptime monitor.
#![forbid(unsafe_code)]

mod config;
mod scheduler;

use std::{error::Error, path::PathBuf, process::ExitCode};

use clap::Parser;
use tokio::signal::unix::{Signal, SignalKind, signal};
use tokio_util::sync::CancellationToken;
use tracing_subscriber::EnvFilter;
use valycheck_store::Store;

use crate::{
    config::{FileConfig, Settings},
    scheduler::{Checks, Handle, Scheduler},
};

/// The database file, inside the data directory.
const DB_FILE: &str = "valycheck.db";

fn main() -> ExitCode {
    let settings = Settings::parse();
    let file = match settings.load_file() {
        Ok(file) => file,
        Err(err) => {
            eprintln!("valycheck: {err}");
            return ExitCode::FAILURE;
        }
    };
    if settings.check_config {
        print!("{}", settings.summary(&file));
        return ExitCode::SUCCESS;
    }
    match EnvFilter::try_new(&settings.log) {
        Ok(filter) => tracing_subscriber::fmt().with_env_filter(filter).init(),
        Err(err) => {
            eprintln!("valycheck: invalid log filter {:?}: {err}", settings.log);
            return ExitCode::FAILURE;
        }
    }
    match serve(settings, file) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            tracing::error!("{err}");
            ExitCode::FAILURE
        }
    }
}

/// Opens the store, syncs the file monitors into it and runs the scheduler
/// until SIGINT or SIGTERM; SIGHUP reloads the config file.
#[tokio::main]
async fn serve(settings: Settings, file: FileConfig) -> Result<(), Box<dyn Error>> {
    std::fs::create_dir_all(&settings.data_dir)?;
    let store = Store::open(&settings.data_dir.join(DB_FILE)).await?;
    let stored = store.monitors().await?;
    scheduler::sync_file_monitors(&store, config::diff(&stored, &file.monitors)).await;

    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;
    let hangup = signal(SignalKind::hangup())?;

    let shutdown = CancellationToken::new();
    let (scheduler, handle) = Scheduler::new(store.clone(), Checks, shutdown.clone());
    let supervisor = tokio::spawn(scheduler.run());
    tokio::spawn(scheduler::log_transitions(handle.subscribe()));
    let reloader = Reloader { path: settings.config, current: file, store: store.clone(), handle };
    let reloader = tokio::spawn(reloader.run(hangup, shutdown.clone()));
    tracing::info!("valycheck started");

    tokio::select! {
        _ = interrupt.recv() => tracing::info!("SIGINT: shutting down"),
        _ = terminate.recv() => tracing::info!("SIGTERM: shutting down"),
    }
    shutdown.cancel();
    supervisor.await?;
    reloader.await?;
    store.close().await;
    Ok(())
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
