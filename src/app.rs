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

use std::{
    error::Error,
    path::{Path, PathBuf},
    sync::Arc,
};

use tokio::{
    net::TcpListener,
    signal::unix::{Signal, SignalKind, signal},
};
use tokio_util::sync::CancellationToken;
use valycheck_notify::Clock;
use valycheck_store::Store;
use valycheck_web::{AppState, AuthConfig, Metrics};

pub use self::alerting::Resolver;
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
    store::open_store,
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
    // Bound before the close, so every way out of `serve` closes the store.
    let served = serve(settings, file, &store).await;
    store.close().await;
    served
}

/// Everything [`run`] does once the store is open, until it stops; the
/// caller closes `store` whatever this returns.
async fn serve(
    settings: Settings,
    mut file: FileConfig,
    store: &Store,
) -> Result<(), Box<dyn Error>> {
    scheduler::sync_at_startup(store, &mut file)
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
    let Parts { metrics, maintenance, mut alerts, scheduler, handle, state } =
        Parts::build(&settings, &file, store, &shutdown, &mut tasks).await?;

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
    if let Some(backups) = crate::backup::job(&settings, store, &shutdown) {
        tasks.spawn_job("scheduled backups", backups);
    }
    let reloader = Reloader {
        path: settings.config,
        current: file,
        store: store.clone(),
        handle,
        alerts,
        maintenance,
        web: state.clone(),
    };
    tasks.spawn_job("reloader", reloader.run(hangup, shutdown.clone()));
    let web = valycheck_web::serve(listener, state, shutdown.clone());
    tasks.spawn("web server", async move { web.await.map_err(|e| e.to_string()) });
    tracing::info!("valycheck started");

    let stopped = stop(&mut tasks, &mut signals, &shutdown).await;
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
        let control = Control::new(handle.clone(), alerts.resolver());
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
/// monitors into the scheduler, its receivers and routes into alerting, its
/// maintenance windows into [`Maintenance`], and its status pages and
/// receivers into the web.
struct Reloader {
    path: Option<PathBuf>,
    current: FileConfig,
    store: Store,
    handle: Handle,
    alerts: Alerts,
    maintenance: Maintenance,
    /// The web server's state, whose clones share what a reload replaces.
    web: AppState,
}

impl Reloader {
    /// Reloads on every `hangup` until `shutdown`.
    async fn run(mut self, mut hangup: Signal, shutdown: CancellationToken) {
        loop {
            tokio::select! {
                () = shutdown.cancelled() => return,
                _ = hangup.recv() => {}
            }
            if let Some(path) = self.path.clone() {
                self.reload(&path).await;
            } else {
                tracing::warn!("SIGHUP: no config file to reload");
            }
        }
    }

    /// Reloads the config file at `path` into every part. A config that
    /// cannot be read leaves them all as they are.
    async fn reload(&mut self, path: &Path) {
        let before = self.current.monitors.clone();
        let pages = self.current.status_pages.clone();
        let reloaded = scheduler::reload(&mut self.current, path, &self.store, &self.handle).await;
        // Paused and stopped, they emit no event to resolve them by. Resolved
        // only once their tasks have stopped, so no beat of theirs fires an
        // alert after the resolve.
        let removed = config::diff(&before, &self.current.monitors).removed;
        reloaded.applied().await;
        self.alerts.resolve_removed(removed).await;
        self.alerts.reload(&self.current, &self.web).await;
        self.maintenance.set_file(self.current.maintenance.clone()).await;
        if self.current.status_pages != pages {
            self.web.set_status_pages(self.current.status_pages.clone());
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

    /// `valycheck.toml` with two monitors, `pages` and one webhook receiver
    /// called `receiver`, every alert routed to it.
    fn reloadable(pages: &str, receiver: &str) -> String {
        format!(
            r#"
[[monitor]]
name = "public-api"
interval = "1h"
labels = {{ env = "prod" }}
check = {{ tcp = {{ host = "127.0.0.1", port = 9 }} }}

[[monitor]]
name = "staging-db"
interval = "1h"
labels = {{ env = "staging" }}
check = {{ tcp = {{ host = "127.0.0.1", port = 9 }} }}
{pages}
[[receiver]]
name = "{receiver}"
webhook = {{ url = "https://{receiver}.example.com/hook" }}

[[route]]
receiver = "{receiver}"
"#
        )
    }

    /// What `addr` answers to `method path` with `headers` and `body`: the
    /// status, the session cookie it sets, if any, and the body.
    async fn http(
        addr: std::net::SocketAddr,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: &str,
    ) -> (u16, Option<String>, String) {
        use std::fmt::Write as _;

        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        let mut request = format!(
            "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nOrigin: http://{addr}\r\n\
             Connection: close\r\nContent-Length: {}\r\n",
            body.len()
        );
        for (name, value) in headers {
            write!(request, "{name}: {value}\r\n").unwrap();
        }
        request.push_str("\r\n");
        request.push_str(body);
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).await.unwrap();
        let (head, body) = response.split_once("\r\n\r\n").unwrap();
        let status = head.split_whitespace().nth(1).unwrap().parse().unwrap();
        let cookie = head.lines().find_map(|line| {
            let (name, value) = line.split_once(": ")?;
            name.eq_ignore_ascii_case("set-cookie")
                .then(|| value.split(';').next().unwrap().to_owned())
        });
        (status, cookie, body.to_owned())
    }

    /// The admin's password in [`Running`].
    const PASSWORD: &str = "correct horse battery";

    /// The app's parts built over the config file at `path`, its web server
    /// listening on `addr` with an admin signed in by `cookie`, and the
    /// reloader the web server's state was cloned into.
    struct Running {
        /// Keeps the database and the config file alive.
        _dir: tempfile::TempDir,
        path: PathBuf,
        store: Store,
        addr: std::net::SocketAddr,
        cookie: String,
        reloader: Reloader,
        /// Never run: the reloads tested change no monitor.
        _scheduler: Scheduler<Store, Checks>,
        shutdown: CancellationToken,
        tasks: Tasks,
    }

    impl Running {
        /// Builds the parts over `config`, as [`run`] does.
        async fn start(config: &str) -> Self {
            use clap::Parser as _;

            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("valycheck.toml");
            std::fs::write(&path, config).unwrap();
            let args = ["--data-dir", dir.path().to_str().unwrap()];
            let args = args.into_iter().chain(["--config", path.to_str().unwrap()]);
            let args = std::iter::once("valycheck").chain(args).chain(["--secure-cookie=false"]);
            let settings = Settings::try_parse_from(args).unwrap();
            let mut file = FileConfig::read(&path).await.unwrap();
            let store = open_store(&settings).await.unwrap();
            scheduler::sync_at_startup(&store, &mut file).await.unwrap();
            let password = PASSWORD.to_owned().into();
            crate::admin::set_password(&store, Some("admin"), password).await.unwrap();
            let shutdown = CancellationToken::new();
            let mut tasks = Tasks::default();
            let Parts { maintenance, mut alerts, scheduler, handle, state, .. } =
                Parts::build(&settings, &file, &store, &shutdown, &mut tasks).await.unwrap();
            // As `serve` does: a removed monitor's alert is resolved through it.
            let forwarding = alerts.forward(handle.subscribe(), store.clone(), shutdown.clone());
            tasks.spawn_job("alert forwarder", forwarding);
            let web = state.clone();
            let (current, store_) = (file, store.clone());
            let reloader =
                Reloader { path: None, current, store: store_, handle, alerts, maintenance, web };
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let serving = valycheck_web::serve(listener, state, shutdown.clone());
            tasks.spawn("web server", async move { serving.await.map_err(|e| e.to_string()) });
            let login = format!("username=admin&password={}", PASSWORD.replace(' ', "+"));
            let (status, cookie, html) = http(addr, "POST", "/login", &[FORM], &login).await;
            assert_eq!(status, 303, "{html}");
            let cookie = cookie.expect("a session cookie");
            Self {
                _dir: dir,
                path,
                store,
                addr,
                cookie,
                reloader,
                _scheduler: scheduler,
                shutdown,
                tasks,
            }
        }

        /// Writes `config` and reloads it, as a SIGHUP does.
        async fn reload(&mut self, config: &str) {
            std::fs::write(&self.path, config).unwrap();
            self.reloader.reload(&self.path).await;
        }

        /// What the web answers to `GET path`, signed in: status and body.
        async fn get(&self, path: &str) -> (u16, String) {
            let signed_in = [("Cookie", self.cookie.as_str())];
            let (status, _, body) = http(self.addr, "GET", path, &signed_in, "").await;
            (status, body)
        }

        async fn stop(mut self) {
            self.shutdown.cancel();
            assert_eq!(self.tasks.drain().await, Ok(()));
            self.store.close().await;
        }
    }

    /// A form post's content type.
    const FORM: (&str, &str) = ("Content-Type", "application/x-www-form-urlencoded");

    #[tokio::test]
    async fn a_reload_publishes_the_reloaded_status_pages_and_receivers_to_the_web() {
        let before = r#"
[[status_page]]
slug = "old"
title = "Old"

[[status_page]]
slug = "kept"
title = "Kept"
matchers = ["env = prod"]
"#;
        let mut app = Running::start(&reloadable(before, "oncall")).await;
        assert_eq!(app.get("/status/old").await.0, 200);
        let (status, html) = app.get("/status/kept").await;
        assert_eq!(status, 200, "{html}");
        assert!(html.contains("public-api") && !html.contains("staging-db"), "{html}");
        let (_, html) = app.get("/receivers").await;
        assert!(html.contains("<h2>oncall</h2>"), "{html}");

        // One page leaves, one changes and one is added; the receiver is
        // replaced by another.
        let after = r#"
[[status_page]]
slug = "kept"
title = "Kept now"
matchers = ["env = staging"]

[[status_page]]
slug = "added"
title = "Added"
"#;
        app.reload(&reloadable(after, "hook")).await;

        let (status, html) = app.get("/status/old").await;
        assert_eq!(status, 404, "{html}");
        assert!(!html.contains("public-api"), "a public 404: {html}");
        let (status, html) = app.get("/status/added").await;
        assert_eq!(status, 200, "{html}");
        assert!(html.contains("<h1>Added</h1>"), "{html}");
        let (status, html) = app.get("/status/kept").await;
        assert_eq!(status, 200, "{html}");
        assert!(html.contains("<h1>Kept now</h1>"), "{html}");
        assert!(html.contains("staging-db") && !html.contains("public-api"), "{html}");
        let (status, html) = app.get("/receivers").await;
        assert_eq!(status, 200, "{html}");
        assert!(html.contains("<h2>hook</h2>") && !html.contains("oncall"), "{html}");
        let test_send = [("Cookie", app.cookie.as_str()), ("HX-Request", "true"), FORM];
        let (status, _, html) =
            http(app.addr, "POST", "/receivers/test", &test_send, "receiver=oncall").await;
        assert_eq!(status, 404, "the receiver is gone: {html}");
        app.stop().await;
    }
}
