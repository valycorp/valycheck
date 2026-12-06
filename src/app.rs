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
    tracing::info!(database = %settings.database(), "store opened");
    scheduler::sync_at_startup(&store, &file)
        .await
        .map_err(|e| format!("cannot sync the file monitors into the store: {e}"))?;

    let mut signals = Signals {
        interrupt: handler(SignalKind::interrupt(), "SIGINT")?,
        terminate: handler(SignalKind::terminate(), "SIGTERM")?,
    };
    let hangup = handler(SignalKind::hangup(), "SIGHUP")?;
    let listen = settings.listen;
    let listener =
        TcpListener::bind(listen).await.map_err(|e| format!("cannot listen on {listen}: {e}"))?;
    let addr = listener
        .local_addr()
        .map_err(|e| format!("cannot read the address listening on {listen}: {e}"))?;
    tracing::info!(server.address = %addr, "listening");

    let shutdown = CancellationToken::new();
    let mut tasks = Tasks::default();
    let Parts { metrics, maintenance, alerts, scheduler, handle, state } =
        Parts::build(&settings, &file, &store, &shutdown, &mut tasks).await?;

    let transitions = scheduler::log_transitions(handle.subscribe(), shutdown.clone());
    tasks.spawn_job("transition log", transitions);
    let events = handle.subscribe();
    tasks.spawn_job("alert forwarder", alerts.forward(events, store.clone(), shutdown.clone()));
    tasks.spawn("scheduler", async move {
        scheduler.run().await.map_err(|e| format!("cannot load monitors: {e}"))
    });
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

/// A handler for the signal `kind`, called `name`, registered now.
fn handler(kind: SignalKind, name: &str) -> Result<Signal, String> {
    signal(kind).map_err(|e| format!("cannot set up the {name} handler: {e}"))
}

/// SIGINT and SIGTERM, registered for the whole run so that one arriving
/// during the drain is seen too.
struct Signals {
    interrupt: Signal,
    terminate: Signal,
}

/// The signals [`stop`] waits for, named as they arrive; [`Signals`] is the
/// process's own, and a test feeds its own.
trait NextSignal {
    /// The next signal, by name.
    async fn next(&mut self) -> &'static str;
}

impl NextSignal for Signals {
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
async fn stop<S: NextSignal>(
    tasks: &mut Tasks,
    signals: &mut S,
    shutdown: &CancellationToken,
) -> Outcome {
    let early = tokio::select! {
        signal = signals.next() => {
            tracing::info!(signal, "shutting down");
            None
        }
        ended = tasks.first_ended() => {
            tracing::error!(reason = %ended, "a task ended on its own: shutting down");
            Some(ended)
        }
    };
    shutdown.cancel();
    let drained = tokio::select! {
        drained = tokio::time::timeout(DRAIN_DEADLINE, tasks.drain()) => {
            let drained = drained.ok();
            if drained.is_none() {
                tracing::warn!(deadline = ?DRAIN_DEADLINE, "still stopping at the drain deadline: aborting the rest");
            }
            drained
        }
        signal = signals.next() => {
            tracing::warn!(signal, "second signal: aborting the rest");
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
        let dir = &settings.data_dir;
        tokio::fs::create_dir_all(dir)
            .await
            .map_err(|e| format!("cannot create data directory {}: {e}", dir.display()))?;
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

#[cfg(test)]
mod tests {
    use std::{
        future::pending,
        io,
        sync::atomic::{AtomicBool, Ordering},
    };

    use tracing_subscriber::util::SubscriberInitExt as _;

    use super::*;

    #[tokio::test]
    async fn a_data_directory_that_cannot_be_created_is_named() {
        let tmp = tempfile::tempdir().unwrap();
        let not_a_dir = tmp.path().join("file");
        std::fs::write(&not_a_dir, "").unwrap();
        let data_dir = not_a_dir.join("data");
        let flag = format!("--data-dir={}", data_dir.display());
        let mut settings =
            <Settings as clap::Parser>::try_parse_from(["valycheck", &flag]).unwrap();
        settings.database_url = None;
        let err = open_store(&settings).await.unwrap_err().to_string();
        let expected = format!("cannot create data directory {}: ", data_dir.display());
        assert!(err.starts_with(&expected), "{err}");
    }

    /// A [`NextSignal`] the test feeds: each value sent is the next signal,
    /// and with none it waits, as it would for no signal to arrive.
    #[derive(Debug)]
    struct FedSignals(tokio::sync::mpsc::UnboundedReceiver<&'static str>);

    impl FedSignals {
        fn new() -> (Self, tokio::sync::mpsc::UnboundedSender<&'static str>) {
            let (sent, received) = tokio::sync::mpsc::unbounded_channel();
            (Self(received), sent)
        }
    }

    impl NextSignal for FedSignals {
        async fn next(&mut self) -> &'static str {
            self.0.recv().await.expect("the test keeps the sender")
        }
    }

    /// Sets `dropped` once dropped: proof that the task holding it ended,
    /// joined or aborted.
    struct OnDrop(Arc<AtomicBool>);

    impl Drop for OnDrop {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    /// A `pending()` task named `name` that sets `dropped` once it ends.
    fn never_ending(name: &'static str, tasks: &mut Tasks) -> Arc<AtomicBool> {
        let dropped = Arc::new(AtomicBool::new(false));
        let guard = OnDrop(Arc::clone(&dropped));
        tasks.spawn_job(name, async move {
            let _guard = guard;
            pending::<()>().await;
        });
        dropped
    }

    /// Every line the log subscriber wrote.
    #[derive(Clone, Default)]
    struct Log(Arc<std::sync::Mutex<Vec<u8>>>);

    impl Log {
        /// A subscriber writing warnings and above into the log.
        fn subscriber(&self) -> impl tracing::Subscriber + Send + Sync + 'static {
            tracing_subscriber::fmt()
                .with_writer(self.clone())
                .with_ansi(false)
                .with_max_level(tracing::Level::WARN)
                .finish()
        }

        fn text(&self) -> String {
            String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
        }
    }

    impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Log {
        type Writer = Self;

        fn make_writer(&'a self) -> Self::Writer {
            self.clone()
        }
    }

    impl io::Write for Log {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().write(buf)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn a_task_failing_during_the_drain_after_a_signal_fails_the_stop() {
        let (mut signals, sent) = FedSignals::new();
        sent.send("SIGTERM").expect("feed a signal");
        let shutdown = CancellationToken::new();
        let mut tasks = Tasks::default();
        tasks.spawn("web server", {
            let shutdown = shutdown.clone();
            async move {
                shutdown.cancelled().await;
                Err("address in use".to_owned())
            }
        });

        let stopped = stop(&mut tasks, &mut signals, &shutdown).await;

        assert_eq!(stopped, Err("web server failed: address in use".to_owned()));
        assert!(shutdown.is_cancelled());
    }

    #[tokio::test(start_paused = true)]
    async fn a_drain_still_running_at_the_deadline_is_aborted_and_logged() {
        let (mut signals, sent) = FedSignals::new();
        sent.send("SIGTERM").expect("feed a signal");
        let shutdown = CancellationToken::new();
        let mut tasks = Tasks::default();
        let web_server = never_ending("web server", &mut tasks);
        let log = Log::default();
        let _logged = log.subscriber().set_default();

        let started = tokio::time::Instant::now();
        let stopped = stop(&mut tasks, &mut signals, &shutdown).await;

        assert_eq!(started.elapsed(), DRAIN_DEADLINE);
        assert_eq!(stopped, Ok(()));
        assert!(web_server.load(Ordering::SeqCst), "the web server was aborted");
        let text = log.text();
        assert!(
            text.contains("still stopping at the drain deadline: aborting the rest deadline=8s"),
            "{text}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_second_signal_aborts_the_rest_of_the_drain() {
        let (mut signals, sent) = FedSignals::new();
        sent.send("SIGTERM").expect("feed a signal");
        sent.send("SIGINT").expect("feed a second signal");
        let shutdown = CancellationToken::new();
        let mut tasks = Tasks::default();
        let web_server = never_ending("web server", &mut tasks);

        let started = tokio::time::Instant::now();
        let stopped = stop(&mut tasks, &mut signals, &shutdown).await;

        assert!(started.elapsed() < DRAIN_DEADLINE);
        assert_eq!(stopped, Ok(()));
        assert!(web_server.load(Ordering::SeqCst), "the web server was aborted");
    }

    #[tokio::test]
    async fn a_task_ending_on_its_own_fails_the_stop_and_stops_the_others() {
        let (mut signals, _quiet) = FedSignals::new();
        let shutdown = CancellationToken::new();
        let mut tasks = Tasks::default();
        tasks.spawn("web server", async { Err("address in use".to_owned()) });
        let scheduler = OnDrop(Arc::new(AtomicBool::new(false)));
        let upkeep = OnDrop(Arc::new(AtomicBool::new(false)));
        let stopped = [Arc::clone(&scheduler.0), Arc::clone(&upkeep.0)];
        for (name, guard) in [("scheduler", scheduler), ("upkeep", upkeep)] {
            let shutdown = shutdown.clone();
            tasks.spawn_job(name, async move {
                let _guard = guard;
                shutdown.cancelled().await;
            });
        }

        let ended = stop(&mut tasks, &mut signals, &shutdown).await;

        assert_eq!(ended, Err("web server failed: address in use".to_owned()));
        assert!(
            stopped.iter().all(|dropped| dropped.load(Ordering::SeqCst)),
            "the scheduler and the upkeep were joined"
        );
    }
}
