use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use std::future::ready;

use tokio::{
    sync::{Semaphore, mpsc::UnboundedReceiver},
    task::JoinHandle,
    time::timeout,
};
use valycheck_core::{Interval, Labels, PushCheck, Source, TcpCheck, Transition, Verdict};

use super::*;

/// An upper bound for waits; the clock is paused, so it costs no real time.
const PATIENCE: Duration = Duration::from_hours(24);

async fn within<T>(fut: impl Future<Output = T>) -> T {
    timeout(PATIENCE, fut).await.expect("timed out")
}

/// An in-memory [`Repo`].
#[derive(Debug, Default)]
struct Memory {
    monitors: Mutex<BTreeMap<MonitorId, Monitor>>,
    states: Mutex<HashMap<MonitorId, Health>>,
    /// How many more reads of a monitor's health fail, as from a store that
    /// cannot be read.
    state_failures: Mutex<usize>,
    /// How many reads of a monitor's health were made.
    state_reads: AtomicUsize,
}

impl Memory {
    fn with(monitors: &[Monitor]) -> Arc<Self> {
        let memory = Self::default();
        for m in monitors {
            memory.put(m.clone());
        }
        Arc::new(memory)
    }

    fn put(&self, monitor: Monitor) {
        self.monitors.lock().unwrap().insert(monitor.id.clone(), monitor);
    }
}

impl Repo for Arc<Memory> {
    fn monitors(&self) -> impl Future<Output = valycheck_store::Result<Vec<Monitor>>> + Send {
        ready(Ok(self.monitors.lock().unwrap().values().cloned().collect()))
    }

    fn monitor(
        &self,
        id: &MonitorId,
    ) -> impl Future<Output = valycheck_store::Result<Option<Monitor>>> + Send {
        ready(Ok(self.monitors.lock().unwrap().get(id).cloned()))
    }

    fn state(
        &self,
        id: &MonitorId,
    ) -> impl Future<Output = valycheck_store::Result<Option<Health>>> + Send {
        self.state_reads.fetch_add(1, Ordering::SeqCst);
        let failed = {
            let mut failures = self.state_failures.lock().unwrap();
            let failed = *failures > 0;
            *failures = failures.saturating_sub(1);
            failed
        };
        if failed {
            ready(Err(valycheck_store::Error::Unsupported("the store is down")))
        } else {
            ready(Ok(self.states.lock().unwrap().get(id).copied()))
        }
    }

    fn states(
        &self,
    ) -> impl Future<Output = valycheck_store::Result<Vec<(MonitorId, Health)>>> + Send {
        let states: Vec<(MonitorId, Health)> =
            self.states.lock().unwrap().iter().map(|(id, health)| (id.clone(), *health)).collect();
        ready(Ok(states))
    }

    fn set_state(
        &self,
        id: &MonitorId,
        health: Health,
    ) -> impl Future<Output = valycheck_store::Result<()>> + Send {
        self.states.lock().unwrap().insert(id.clone(), health);
        ready(Ok(()))
    }

    fn append_beat(&self, beat: &Beat) -> impl Future<Output = valycheck_store::Result<()>> + Send {
        self.states.lock().unwrap().insert(beat.monitor.clone(), beat.health);
        ready(Ok(()))
    }
}

/// One call of the fake runner.
#[derive(Debug)]
struct Call {
    at: Instant,
    check: Check,
}

/// A fake [`Runner`]: reports each call, then returns the next scripted
/// outcome (up once the script is done), or never returns when `hang`.
#[derive(Debug)]
struct Script {
    outcomes: Mutex<VecDeque<Outcome>>,
    calls: mpsc::UnboundedSender<Call>,
    hang: bool,
    in_flight: Arc<AtomicUsize>,
}

/// Counts a call in flight until dropped.
struct InFlight(Arc<AtomicUsize>);

impl Drop for InFlight {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Runner for Script {
    async fn run(&self, check: &Check) -> Outcome {
        self.in_flight.fetch_add(1, Ordering::SeqCst);
        let _guard = InFlight(Arc::clone(&self.in_flight));
        self.calls.send(Call { at: Instant::now(), check: check.clone() }).unwrap();
        if self.hang {
            std::future::pending::<()>().await;
        }
        self.outcomes.lock().unwrap().pop_front().unwrap_or_else(up)
    }
}

fn up() -> Outcome {
    Outcome { verdict: Verdict::Up, latency: Some(Duration::from_millis(5)), cert_expires_at: None }
}

fn down() -> Outcome {
    Outcome {
        verdict: Verdict::Down { reason: "refused".to_owned() },
        latency: None,
        cert_expires_at: None,
    }
}

fn tcp(name: &str, host: &str, secs: u64, retries: u8) -> Monitor {
    Monitor::new(valycheck_core::MonitorParts {
        id: MonitorId::new(name),
        name: name.to_owned(),
        interval: Interval::new(Duration::from_secs(secs)).unwrap(),
        retries,
        labels: Labels::new(),
        source: Source::File,
        badges: false,
        check: Check::Tcp(TcpCheck { host: host.parse().unwrap(), port: 80 }),
    })
    .unwrap()
}

fn host(call: &Call) -> &str {
    match &call.check {
        Check::Tcp(tcp) => tcp.host.as_str(),
        other => panic!("runner called for {other:?}"),
    }
}

/// A running scheduler over a [`Memory`] and a [`Script`].
struct Harness {
    repo: Arc<Memory>,
    handle: Handle,
    events: broadcast::Receiver<Event>,
    calls: UnboundedReceiver<Call>,
    in_flight: Arc<AtomicUsize>,
    shutdown: CancellationToken,
    supervisor: JoinHandle<valycheck_store::Result<()>>,
}

impl Harness {
    fn start(monitors: &[Monitor], outcomes: Vec<Outcome>, hang: bool) -> Self {
        let repo = Memory::with(monitors);
        let (calls_tx, calls) = mpsc::unbounded_channel();
        let in_flight = Arc::new(AtomicUsize::new(0));
        let script = Script {
            outcomes: Mutex::new(outcomes.into()),
            calls: calls_tx,
            hang,
            in_flight: Arc::clone(&in_flight),
        };
        let shutdown = CancellationToken::new();
        let (scheduler, handle) = Scheduler::new(Arc::clone(&repo), script, shutdown.clone());
        let events = handle.subscribe();
        let supervisor = tokio::spawn(scheduler.run());
        Self { repo, handle, events, calls, in_flight, shutdown, supervisor }
    }

    async fn calls(&mut self, n: usize) -> Vec<Call> {
        let mut calls = Vec::with_capacity(n);
        while calls.len() < n {
            calls.push(within(self.calls.recv()).await.unwrap());
        }
        calls
    }

    /// Cancels the scheduler and waits for it to drain.
    async fn stop(self) -> broadcast::Receiver<Event> {
        self.shutdown.cancel();
        within(self.supervisor).await.unwrap().unwrap();
        self.events
    }
}

/// The gaps between consecutive calls.
fn gaps(calls: &[Call]) -> Vec<Duration> {
    calls.windows(2).map(|w| w[1].at.duration_since(w[0].at)).collect()
}

#[tokio::test(start_paused = true)]
async fn first_tick_is_jittered_within_one_interval_then_the_interval_is_honoured() {
    let started = Instant::now();
    let mut h = Harness::start(&[tcp("a", "a.test", 30, 0)], vec![], false);
    let calls = h.calls(4).await;
    assert!(calls[0].at.duration_since(started) < Duration::from_secs(30));
    assert_eq!(gaps(&calls), [Duration::from_secs(30); 3]);
    h.stop().await;
}

#[tokio::test(start_paused = true)]
async fn restart_picks_up_the_new_config_and_keeps_the_health() {
    let mut h = Harness::start(&[tcp("a", "old.test", 30, 5)], vec![down(), down()], false);
    let first = h.calls(1).await;
    assert_eq!(host(&first[0]), "old.test");

    h.repo.put(tcp("a", "new.test", 10, 5));
    h.handle.send(Command::Restart(MonitorId::new("a"))).await.unwrap();
    let calls = h.calls(3).await;
    assert!(calls.iter().all(|c| host(c) == "new.test"), "{calls:?}");
    assert_eq!(gaps(&calls), [Duration::from_secs(10); 2]);

    let healths: Vec<Health> = beats(&mut h.stop().await).iter().map(|b| b.health).collect();
    // The second failure, after the restart, continues the retry count.
    assert_eq!(healths[..2], [Health::Pending { attempt: 1 }, Health::Pending { attempt: 2 }]);
}

#[tokio::test(start_paused = true)]
async fn shutdown_cancels_checks_in_flight_and_drains_every_task() {
    let monitors = [tcp("a", "a.test", 30, 0), tcp("b", "b.test", 60, 0)];
    let mut h = Harness::start(&monitors, vec![], true);
    h.calls(2).await;
    assert_eq!(h.in_flight.load(Ordering::SeqCst), 2);
    let in_flight = Arc::clone(&h.in_flight);
    h.stop().await;
    assert_eq!(in_flight.load(Ordering::SeqCst), 0);
}

/// Every event left in `events`.
fn drain(events: &mut broadcast::Receiver<Event>) -> Vec<Event> {
    std::iter::from_fn(|| events.try_recv().ok()).collect()
}

fn beats(events: &mut broadcast::Receiver<Event>) -> Vec<Beat> {
    drain(events)
        .into_iter()
        .filter_map(|e| match e {
            Event::Beat(beat) => Some(beat),
            _ => None,
        })
        .collect()
}

#[tokio::test(start_paused = true)]
async fn each_change_of_health_kind_publishes_exactly_one_transition() {
    let outcomes = vec![down(), down(), down(), up(), up(), down()];
    let mut h = Harness::start(&[tcp("a", "a.test", 30, 1)], outcomes, false);
    let mut seen = Vec::new();
    while seen.iter().filter(|e| matches!(e, Event::Beat(_))).count() < 6 {
        seen.push(within(h.events.recv()).await.unwrap());
    }
    seen.extend(drain(&mut h.stop().await));

    let pending = Health::Pending { attempt: 1 };
    let mut transitions = Vec::new();
    let mut prev = None;
    for event in &seen {
        match event {
            Event::State { health, .. } => prev = Some(*health),
            Event::Beat(beat) => prev = Some(beat.health),
            Event::Transition { transition, .. } => {
                assert_eq!(Some(transition.to), prev, "a transition follows its beat");
                transitions.push((transition.from, transition.to));
            }
        }
    }
    assert_eq!(
        transitions[..4],
        [
            (Health::Up, pending),
            (pending, Health::Down),
            (Health::Down, Health::Up),
            (Health::Up, pending),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn health_is_restored_from_the_store_on_start() {
    let repo_monitor = tcp("a", "a.test", 30, 0);
    let mut h = Harness::start(&[repo_monitor], vec![], false);
    // The harness starts at once; set the state through a restart instead.
    h.calls(1).await;
    h.repo.states.lock().unwrap().insert(MonitorId::new("a"), Health::Down);
    h.handle.send(Command::Restart(MonitorId::new("a"))).await.unwrap();
    h.calls(1).await;
    let events = drain(&mut h.stop().await);
    let after_restart: Vec<_> = events
        .iter()
        .skip_while(|e| !matches!(e, Event::State { health: Health::Down, .. }))
        .collect();
    assert!(
        matches!(
            after_restart.as_slice(),
            [
                Event::State { health: Health::Down, .. },
                Event::Beat(Beat { health: Health::Up, .. }),
                Event::Transition { transition: Transition { from: Health::Down, .. }, .. },
                ..
            ]
        ),
        "{events:?}"
    );
}

/// `monitor` with the label `name = value` added.
fn with_label(monitor: Monitor, name: &str, value: &str) -> Monitor {
    let mut parts = monitor.into_parts();
    parts.labels.insert(name.to_owned(), value.to_owned());
    Monitor::new(parts).unwrap()
}

/// A push token long enough for [`PushCheck::new`].
const TOKEN: &str = "tok-0123456789abc";

fn push(name: &str, token: &str, secs: u64, grace: Option<u64>, retries: u8) -> Monitor {
    let mut check = PushCheck::new(token.to_owned()).unwrap();
    check.grace = grace.map(|s| Interval::new(Duration::from_secs(s)).unwrap());
    let mut monitor = tcp(name, "unused", secs, retries);
    monitor.check = Check::Push(check);
    monitor
}

impl Harness {
    /// Waits for the next beat of `id`.
    async fn beat_of(&mut self, id: &str) -> Beat {
        loop {
            if let Event::Beat(beat) = within(self.events.recv()).await.unwrap()
                && beat.monitor.as_str() == id
            {
                return beat;
            }
        }
    }

    /// Waits until `id`'s task has started.
    async fn started(&mut self, id: &str) {
        loop {
            if let Event::State { monitor, .. } = within(self.events.recv()).await.unwrap()
                && monitor.as_str() == id
            {
                return;
            }
        }
    }
}

fn reason(beat: &Beat) -> &str {
    match &beat.outcome.verdict {
        Verdict::Down { reason } => reason,
        Verdict::Up => "",
    }
}

#[tokio::test(start_paused = true)]
async fn pushes_within_the_grace_keep_a_push_monitor_up() {
    let mut h = Harness::start(&[push("p", TOKEN, 30, Some(10), 0)], vec![], false);
    h.started("p").await;
    let pushes = h.handle.pushes();
    for _ in 0..4 {
        // Later than the interval, within the grace.
        tokio::time::sleep(Duration::from_secs(35)).await;
        pushes.push(TOKEN, up()).unwrap();
        assert_eq!(h.beat_of("p").await.health, Health::Up);
    }
    assert!(h.calls.try_recv().is_err(), "the runner ran for a push monitor");
    let events = drain(&mut h.stop().await);
    assert!(!events.iter().any(|e| matches!(e, Event::Beat(b) if b.health != Health::Up)));
}

#[tokio::test(start_paused = true)]
async fn missing_pushes_go_pending_then_down_and_a_push_brings_it_back() {
    let mut h = Harness::start(&[push("p", TOKEN, 30, None, 1)], vec![], false);
    h.started("p").await;
    let started = Instant::now();
    let mut missed = Vec::new();
    for _ in 0..3 {
        missed.push(h.beat_of("p").await);
    }
    assert_eq!(started.elapsed(), Duration::from_secs(90), "one miss per window");
    let healths: Vec<_> = missed.iter().map(|b| b.health).collect();
    assert_eq!(healths, [Health::Pending { attempt: 1 }, Health::Down, Health::Down]);
    assert!(missed.iter().all(|b| reason(b) == "no push within 30s"), "{missed:?}");

    let pushes = h.handle.pushes();
    pushes.push(TOKEN, up()).unwrap();
    assert_eq!(h.beat_of("p").await.health, Health::Up);
    // A push reporting down counts as a failure, through the retries.
    pushes.push(TOKEN, down()).unwrap();
    let beat = h.beat_of("p").await;
    assert_eq!((beat.health, reason(&beat)), (Health::Pending { attempt: 1 }, "refused"));
    h.stop().await;
}

#[tokio::test(start_paused = true)]
async fn only_running_push_monitors_take_pushes() {
    let mut h = Harness::start(&[push("p", TOKEN, 30, None, 0)], vec![], false);
    h.started("p").await;
    let pushes = h.handle.pushes();
    assert_eq!(pushes.push("other", up()), Err(UnknownToken));
    assert_eq!(pushes.push("to", up()), Err(UnknownToken));
    assert_eq!(pushes.push(TOKEN, up()), Ok(()));

    h.handle.send(Command::Remove(MonitorId::new("p"))).await.unwrap();
    within(async {
        while pushes.push(TOKEN, up()).is_ok() {
            tokio::task::yield_now().await;
        }
    })
    .await;
    h.stop().await;
}

#[tokio::test(start_paused = true)]
async fn push_monitors_never_run_and_removed_monitors_stop() {
    let mut h =
        Harness::start(&[push("p", TOKEN, 30, None, 0), tcp("a", "a.test", 30, 0)], vec![], false);
    let calls = h.calls(3).await;
    assert!(calls.iter().all(|c| host(c) == "a.test"));

    h.handle.send(Command::Remove(MonitorId::new("a"))).await.unwrap();
    tokio::time::sleep(Duration::from_secs(300)).await;
    assert!(h.calls.try_recv().is_err(), "a removed monitor ran");
    let events = drain(&mut h.stop().await);
    assert!(events.contains(&Event::State { monitor: MonitorId::new("p"), health: Health::Up }));
    // Only missed pushes are recorded for p.
    assert!(
        events
            .iter()
            .filter_map(|e| match e {
                Event::Beat(b) if b.monitor.as_str() == "p" => Some(b),
                _ => None,
            })
            .all(|b| reason(b) == "no push within 30s")
    );
}

#[tokio::test(start_paused = true)]
async fn checks_record_their_duration_lag_and_beat_write() {
    let repo = Memory::with(&[tcp("a", "a.test", 30, 0)]);
    let (calls, _calls_rx) = mpsc::unbounded_channel();
    let script = Script {
        outcomes: Mutex::new(VecDeque::new()),
        calls,
        hang: false,
        in_flight: Arc::default(),
    };
    let shutdown = CancellationToken::new();
    let metrics = Metrics::default();
    let (scheduler, handle) = Scheduler::new(repo, script, shutdown.clone());
    let scheduler = scheduler.with_metrics(metrics.clone());
    let mut events = handle.subscribe();
    let supervisor = tokio::spawn(scheduler.run());
    while !matches!(within(events.recv()).await.unwrap(), Event::Beat(_)) {}
    shutdown.cancel();
    within(supervisor).await.unwrap().unwrap();

    let text = metrics.encode().unwrap();
    for line in [
        "valycheck_check_duration_seconds_count{kind=\"tcp\"} 1",
        "valycheck_scheduler_lag_seconds_count 1",
        "valycheck_store_query_duration_seconds_count{query=\"append_beat\"} 1",
    ] {
        assert!(text.lines().any(|l| l == line), "no {line:?} in:\n{text}");
    }
}

#[tokio::test(start_paused = true)]
async fn add_starts_a_monitor() {
    let mut h = Harness::start(&[], vec![], false);
    h.handle.send(Command::Add(tcp("a", "added.test", 30, 0))).await.unwrap();
    assert_eq!(host(&h.calls(1).await[0]), "added.test");
    h.stop().await;
}

#[test]
fn jitter_stays_within_one_period() {
    let period = Duration::from_secs(30);
    assert_eq!(jitter(period, 0), Duration::ZERO);
    assert_eq!(jitter(period, 1024), Duration::ZERO);
    assert_eq!(jitter(period, 512), Duration::from_secs(15));
    assert_eq!(jitter(period, u64::MAX), period.checked_div(1024).unwrap() * 1023);
}

const FILE_V1: &str = r#"
[[monitor]]
name = "a"
interval = "30s"
check = { tcp = { host = "a.test", port = 80 } }

[[monitor]]
name = "b"
interval = "30s"
check = { tcp = { host = "b.test", port = 80 } }
"#;

const FILE_V2: &str = r#"
[[monitor]]
name = "a"
interval = "10s"
check = { tcp = { host = "a.test", port = 80 } }

[[monitor]]
name = "c"
interval = "30s"
check = { tcp = { host = "c.test", port = 80 } }
"#;

fn queued<S, R>(scheduler: &mut Scheduler<S, R>) -> Vec<Command> {
    std::iter::from_fn(|| scheduler.commands.try_recv().ok()).map(|queued| queued.command).collect()
}

async fn stored_names(store: &Store) -> Vec<String> {
    store.monitors().await.unwrap().into_iter().map(|m| m.name().to_owned()).collect()
}

#[tokio::test]
async fn reload_syncs_the_store_and_sends_commands() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("valycheck.db")).await.unwrap();
    let path = dir.path().join("valycheck.toml");
    let (mut scheduler, handle) = Scheduler::new(store.clone(), Checks, CancellationToken::new());
    let mut current = FileConfig::default();

    std::fs::write(&path, FILE_V1).unwrap();
    reload(&mut current, &path, &store, &handle).await;
    let added: Vec<_> = queued(&mut scheduler);
    assert!(
        matches!(added.as_slice(), [Command::Add(a), Command::Add(b)] if a.name() == "a" && b.name() == "b")
    );
    assert_eq!(stored_names(&store).await, ["a", "b"]);

    std::fs::write(&path, FILE_V2).unwrap();
    reload(&mut current, &path, &store, &handle).await;
    let next = queued(&mut scheduler);
    assert!(
        matches!(next.as_slice(), [Command::Add(c), Command::Restart(a), Command::Pause(b)]
            if c.name() == "c" && a.as_str() == "a" && b.as_str() == "b"),
        "{next:?}"
    );
    // b left the file: paused as the scheduler applies the command, and
    // kept, not deleted.
    assert_eq!(store.state(&MonitorId::new("b")).await.unwrap(), None);
    scheduler.apply(Command::Pause(MonitorId::new("b"))).await;
    assert_eq!(stored_names(&store).await, ["a", "b", "c"]);
    assert_eq!(store.state(&MonitorId::new("b")).await.unwrap(), Some(Health::Paused));
    let a = store.monitor(&MonitorId::new("a")).await.unwrap().unwrap();
    assert_eq!(a.interval().as_duration(), Duration::from_secs(10));

    std::fs::write(&path, "[[monitor]]\nname = \"a\"\n").unwrap();
    reload(&mut current, &path, &store, &handle).await;
    assert_eq!(queued(&mut scheduler), []);
    assert_eq!(current.monitors.len(), 2);
    assert_eq!(stored_names(&store).await, ["a", "b", "c"]);
}

fn beat_for(id: &MonitorId) -> Beat {
    Beat { monitor: id.clone(), at: Timestamp::now(), outcome: up(), health: Health::Up }
}

#[tokio::test]
async fn a_monitor_leaving_the_file_is_paused_with_its_history_and_revived_when_it_returns() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("valycheck.db")).await.unwrap();
    let path = dir.path().join("valycheck.toml");
    let (mut scheduler, handle) = Scheduler::new(store.clone(), Checks, CancellationToken::new());
    let mut current = FileConfig::default();
    let b = MonitorId::new("b");

    std::fs::write(&path, FILE_V1).unwrap();
    reload(&mut current, &path, &store, &handle).await;
    queued(&mut scheduler);
    store.append_beat(&beat_for(&b)).await.unwrap();
    store.append_beat(&beat_for(&b)).await.unwrap();

    std::fs::write(&path, FILE_V2).unwrap();
    reload(&mut current, &path, &store, &handle).await;
    let removed = queued(&mut scheduler);
    assert!(removed.contains(&Command::Pause(b.clone())), "{removed:?}");
    scheduler.apply(Command::Pause(b.clone())).await;
    assert_eq!(store.state(&b).await.unwrap(), Some(Health::Paused));
    assert_eq!(store.latest_beats(&b, 10).await.unwrap().len(), 2);

    std::fs::write(&path, FILE_V1).unwrap();
    reload(&mut current, &path, &store, &handle).await;
    let back = queued(&mut scheduler);
    assert!(back.iter().any(|c| matches!(c, Command::Add(m) if m.id == b)), "{back:?}");
    assert_eq!(store.state(&b).await.unwrap(), Some(Health::Up));
    assert_eq!(store.latest_beats(&b, 10).await.unwrap().len(), 2);
    assert_eq!(stored_names(&store).await, ["a", "b", "c"]);
}

#[tokio::test]
async fn startup_pauses_monitors_gone_from_the_file_and_revives_returning_ones() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("valycheck.db")).await.unwrap();
    let path = dir.path().join("valycheck.toml");
    let b = MonitorId::new("b");

    std::fs::write(&path, FILE_V1).unwrap();
    sync_at_startup(&store, &mut FileConfig::load(&path).unwrap()).await.unwrap();
    store.append_beat(&beat_for(&b)).await.unwrap();

    std::fs::write(&path, FILE_V2).unwrap();
    sync_at_startup(&store, &mut FileConfig::load(&path).unwrap()).await.unwrap();
    assert_eq!(store.state(&b).await.unwrap(), Some(Health::Paused));
    assert_eq!(store.latest_beats(&b, 10).await.unwrap().len(), 1);

    // b comes back unchanged, so only its pause marks it as gone.
    std::fs::write(&path, FILE_V1).unwrap();
    sync_at_startup(&store, &mut FileConfig::load(&path).unwrap()).await.unwrap();
    assert_eq!(store.state(&b).await.unwrap(), Some(Health::Up));
    assert_eq!(store.latest_beats(&b, 10).await.unwrap().len(), 1);
    assert_eq!(store.state(&MonitorId::new("c")).await.unwrap(), Some(Health::Paused));
}

/// The store as a scheduler [`Repo`] that holds every beat a task stores
/// until the test gives it a permit, and says when a task starts storing one.
#[derive(Debug)]
struct Holding {
    store: Store,
    gate: Arc<Semaphore>,
    /// Sent as a task starts storing a beat.
    storing: mpsc::UnboundedSender<()>,
    /// The beats stored and the pauses written, in order.
    writes: Arc<Mutex<Vec<&'static str>>>,
}

impl Repo for Holding {
    fn monitors(&self) -> impl Future<Output = valycheck_store::Result<Vec<Monitor>>> + Send {
        self.store.monitors()
    }

    fn monitor(
        &self,
        id: &MonitorId,
    ) -> impl Future<Output = valycheck_store::Result<Option<Monitor>>> + Send {
        self.store.monitor(id)
    }

    fn state(
        &self,
        id: &MonitorId,
    ) -> impl Future<Output = valycheck_store::Result<Option<Health>>> + Send {
        self.store.state(id)
    }

    fn states(
        &self,
    ) -> impl Future<Output = valycheck_store::Result<Vec<(MonitorId, Health)>>> + Send {
        self.store.states()
    }

    fn set_state(
        &self,
        id: &MonitorId,
        health: Health,
    ) -> impl Future<Output = valycheck_store::Result<()>> + Send {
        self.writes.lock().unwrap().push("pause");
        self.store.set_state(id, health)
    }

    fn append_beat(&self, beat: &Beat) -> impl Future<Output = valycheck_store::Result<()>> + Send {
        self.storing.send(()).unwrap();
        async move {
            let _permit = self.gate.acquire().await.unwrap();
            let stored = self.store.append_beat(beat).await;
            self.writes.lock().unwrap().push("beat");
            stored
        }
    }
}

const FILE_PUSH: &str = r#"
[[monitor]]
name = "b"
interval = "30s"
check = { push = { token = "tok-0123456789abc" } }
"#;

#[tokio::test]
async fn a_file_monitor_that_left_the_config_is_paused_once_its_task_has_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("valycheck.db")).await.unwrap();
    let path = dir.path().join("valycheck.toml");
    std::fs::write(&path, FILE_PUSH).unwrap();
    sync_at_startup(&store, &mut FileConfig::load(&path).unwrap()).await.unwrap();
    let mut current = FileConfig::load(&path).unwrap();
    let b = MonitorId::new("b");

    let (storing, mut storing_rx) = mpsc::unbounded_channel();
    let writes = Arc::new(Mutex::new(Vec::new()));
    let gate = Arc::new(Semaphore::new(0));
    let holding = Holding {
        store: store.clone(),
        gate: Arc::clone(&gate),
        storing,
        writes: Arc::clone(&writes),
    };
    let (calls, _ran) = mpsc::unbounded_channel();
    let script =
        Script { outcomes: Mutex::default(), calls, hang: false, in_flight: Arc::default() };
    let shutdown = CancellationToken::new();
    let (scheduler, handle) = Scheduler::new(holding, script, shutdown.clone());
    let supervisor = tokio::spawn(scheduler.run());

    // A push makes b's task store a beat, which the repo holds in flight.
    let pushes = handle.pushes();
    let pushed = async {
        while pushes.push(TOKEN, up()).is_err() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    timeout(Duration::from_secs(10), pushed).await.expect("b's inbox never opened");
    timeout(Duration::from_secs(10), storing_rx.recv()).await.unwrap().unwrap();

    // b left the file while its beat is in flight. The scheduler stops b,
    // which waits for the beat, and the pause is stored only then.
    std::fs::write(&path, "").unwrap();
    reload(&mut current, &path, &store, &handle).await;
    assert_eq!(store.state(&b).await.unwrap(), None);
    gate.add_permits(4);
    let paused = async {
        while store.state(&b).await.unwrap() != Some(Health::Paused) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    timeout(Duration::from_secs(10), paused).await.expect("b was never paused");
    assert_eq!(writes.lock().unwrap().as_slice(), ["beat", "pause"]);
    assert_eq!(store.latest_beats(&b, 10).await.unwrap().len(), 1);

    shutdown.cancel();
    timeout(Duration::from_secs(10), supervisor).await.expect("timed out").unwrap().unwrap();
    store.close().await;
}

#[tokio::test]
async fn a_ui_monitor_is_paused_once_its_task_has_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("valycheck.db")).await.unwrap();
    let mut monitor = push("u", TOKEN, 30, None, 0);
    monitor.source = Source::Ui;
    store.insert_monitor(&monitor).await.unwrap();
    let u = monitor.id.clone();

    let (storing, mut storing_rx) = mpsc::unbounded_channel();
    let writes = Arc::new(Mutex::new(Vec::new()));
    let gate = Arc::new(Semaphore::new(0));
    let holding = Holding {
        store: store.clone(),
        gate: Arc::clone(&gate),
        storing,
        writes: Arc::clone(&writes),
    };
    let (calls, _ran) = mpsc::unbounded_channel();
    let script =
        Script { outcomes: Mutex::default(), calls, hang: false, in_flight: Arc::default() };
    let shutdown = CancellationToken::new();
    let (scheduler, handle) = Scheduler::new(holding, script, shutdown.clone());
    let mut events = handle.subscribe();
    let supervisor = tokio::spawn(scheduler.run());
    let mut states = async || loop {
        if let Event::State { monitor, health } = events.recv().await.unwrap()
            && monitor == u
        {
            return health;
        }
    };
    timeout(Duration::from_secs(10), states()).await.expect("u never started");

    // A push makes u's task store a beat, which the repo holds in flight.
    let pushes = handle.pushes();
    pushes.push(TOKEN, up()).unwrap();
    timeout(Duration::from_secs(10), storing_rx.recv()).await.unwrap().unwrap();

    // The UI pauses u while its beat is in flight, as `set_health` does:
    // the pause is stored, then the scheduler pauses u. The beat lands over
    // the first write; the scheduler stores the pause again once u's task
    // has stopped, and starts u from it.
    store.set_state(&u, Health::Paused).await.unwrap();
    valycheck_web::MonitorControl::pause(&handle, u.clone()).await.unwrap();
    gate.add_permits(4);
    let restarted = timeout(Duration::from_secs(10), states()).await.expect("u never restarted");
    assert_eq!(restarted, Health::Paused);
    assert_eq!(store.state(&u).await.unwrap(), Some(Health::Paused));
    assert_eq!(writes.lock().unwrap().as_slice(), ["beat", "pause"]);

    // Paused, u takes no push: no beat is stored once every task has ended.
    pushes.push(TOKEN, up()).unwrap();
    shutdown.cancel();
    timeout(Duration::from_secs(10), supervisor).await.expect("timed out").unwrap().unwrap();
    assert!(storing_rx.try_recv().is_err());
    assert_eq!(store.latest_beats(&u, 10).await.unwrap().len(), 1);
    store.close().await;
}

#[tokio::test]
async fn a_ui_resume_queued_behind_a_pause_is_not_stored_over() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("valycheck.db")).await.unwrap();
    // Checks hang, so u's restarted task stores no beat over the health.
    let (calls, _ran) = mpsc::unbounded_channel();
    let script =
        Script { outcomes: Mutex::default(), calls, hang: true, in_flight: Arc::default() };
    let shutdown = CancellationToken::new();
    let (mut scheduler, handle) = Scheduler::new(store.clone(), script, shutdown.clone());
    let mut monitor = tcp("u", "u.test", 30, 0);
    monitor.source = Source::Ui;
    store.insert_monitor(&monitor).await.unwrap();
    let u = monitor.id.clone();

    // The UI pauses u, then resumes it before the scheduler has applied the
    // pause, as `set_health` does each: store the health, then queue.
    store.set_state(&u, Health::Paused).await.unwrap();
    valycheck_web::MonitorControl::pause(&handle, u.clone()).await.unwrap();
    store.set_state(&u, Health::Up).await.unwrap();
    valycheck_web::MonitorControl::resume(&handle, u.clone()).await.unwrap();

    let commands = queued(&mut scheduler);
    assert_eq!(
        commands,
        [Command::Pause(u.clone()), Command::Restart(u.clone()), Command::Resume(u.clone())]
    );
    for command in commands {
        scheduler.apply(command).await;
    }
    assert_eq!(store.state(&u).await.unwrap(), Some(Health::Up));
    shutdown.cancel();
    store.close().await;
}

/// Each of `monitor`'s events as its kind and the health it carries.
fn healths(events: &[Event], monitor: &str) -> Vec<(&'static str, Health)> {
    events
        .iter()
        .filter(|e| e.monitor().as_str() == monitor)
        .map(|e| match e {
            Event::State { health, .. } => ("state", *health),
            Event::Beat(beat) => ("beat", beat.health),
            Event::Transition { transition, .. } => ("transition", transition.to),
        })
        .collect()
}

/// A window over `team = db` from a day ago until a day from now.
fn db_window() -> Windows {
    let now = Timestamp::now();
    let day = Duration::from_hours(24);
    let matchers = vec!["team = db".parse().unwrap()];
    let (start, end) = (now.checked_sub(day).unwrap(), now.checked_add(day).unwrap());
    std::iter::once(valycheck_notify::Window::once("upgrade", matchers, start, end).unwrap())
        .collect()
}

#[tokio::test(start_paused = true)]
async fn a_monitor_in_a_maintenance_window_never_transitions_and_resumes_after() {
    let db = with_label(tcp("db", "db.test", 30, 0), "team", "db");
    let repo = Memory::with(&[db, tcp("api", "api.test", 30, 0)]);
    let (calls_tx, mut calls) = mpsc::unbounded_channel();
    // Down throughout: the first four checks of each monitor.
    let outcomes = Mutex::new(vec![down(); 8].into());
    let script = Script { outcomes, calls: calls_tx, hang: false, in_flight: Arc::default() };
    let (windows, maintenance) = watch::channel(db_window());
    let shutdown = CancellationToken::new();
    let (scheduler, handle) = Scheduler::new(Arc::clone(&repo), script, shutdown.clone());
    let mut events = handle.subscribe();
    let supervisor = tokio::spawn(scheduler.with_maintenance(maintenance).run());

    // Two beats each in the window; under the paused clock each call's beat
    // is stored and published before the call is seen here.
    for _ in 0..4 {
        within(calls.recv()).await.unwrap();
    }
    // The window is gone: two more each.
    windows.send_replace(Windows::default());
    for _ in 0..4 {
        within(calls.recv()).await.unwrap();
    }
    tokio::task::yield_now().await;
    shutdown.cancel();
    within(supervisor).await.unwrap().unwrap();
    let seen = drain(&mut events);

    let db = healths(&seen, "db");
    assert_eq!(
        db[..7],
        [
            ("state", Health::Up),
            ("state", Health::Maintenance),
            ("beat", Health::Maintenance),
            ("beat", Health::Maintenance),
            // Out of the window: from Up, and down at once.
            ("state", Health::Up),
            ("beat", Health::Down),
            ("transition", Health::Down),
        ],
        "{db:?}"
    );
    // Not covered, the other monitor went down at its first beat.
    let api = healths(&seen, "api");
    assert_eq!(api[1..3], [("beat", Health::Down), ("transition", Health::Down)], "{api:?}");
}

/// A [`Runner`] whose first run panics and whose later runs pass.
struct CrashesOnce(AtomicUsize);

#[allow(clippy::unused_async_trait_impl, reason = "the trait's future, ready at once")]
impl Runner for CrashesOnce {
    async fn run(&self, _: &Check) -> Outcome {
        assert!(self.0.fetch_add(1, Ordering::SeqCst) > 0, "the check crashed");
        up()
    }
}

#[tokio::test(start_paused = true)]
async fn a_monitor_whose_check_panicked_is_started_again_and_checked() {
    let repo = Memory::with(&[tcp("a", "a.test", 30, 0)]);
    let shutdown = CancellationToken::new();
    let (scheduler, handle) =
        Scheduler::new(repo, CrashesOnce(AtomicUsize::new(0)), shutdown.clone());
    let mut events = handle.subscribe();
    let supervisor = tokio::spawn(scheduler.run());

    let mut seen = Vec::new();
    let beat = loop {
        match within(events.recv()).await.unwrap() {
            Event::Beat(beat) => break beat,
            other => seen.push(other),
        }
    };
    // Started, crashed in its first check, started again after the backoff.
    let started = seen.iter().filter(|e| matches!(e, Event::State { .. })).count();
    assert_eq!(started, 2, "{seen:?}");
    assert_eq!((beat.monitor.as_str(), beat.health), ("a", Health::Up));
    shutdown.cancel();
    within(supervisor).await.unwrap().unwrap();
}

#[tokio::test(start_paused = true)]
async fn the_injected_clock_moves_a_monitor_into_and_out_of_a_window() {
    let origin: Timestamp = "2026-06-01T00:00:00Z".parse().unwrap();
    let at = |secs: i64| origin.checked_add(jiff::SignedDuration::from_secs(secs)).unwrap();
    let matchers = vec!["team = db".parse().unwrap()];
    // From a minute in until two: two of the 30s beats, whatever the jitter.
    let window = valycheck_notify::Window::once("upgrade", matchers, at(60), at(120)).unwrap();
    let db = with_label(tcp("db", "db.test", 30, 0), "team", "db");
    let (calls, _calls) = mpsc::unbounded_channel();
    let script =
        Script { outcomes: Mutex::default(), calls, hang: false, in_flight: Arc::default() };
    let shutdown = CancellationToken::new();
    let (scheduler, handle) = Scheduler::new(Memory::with(&[db]), script, shutdown.clone());
    let (_windows, maintenance) = watch::channel(std::iter::once(window).collect());
    let scheduler = scheduler.with_maintenance(maintenance).with_clock(Clock::starting_at(origin));
    let mut events = handle.subscribe();
    let supervisor = tokio::spawn(scheduler.run());

    let mut seen = Vec::new();
    while seen.iter().filter(|e| matches!(e, Event::Beat(_))).count() < 5 {
        seen.push(within(events.recv()).await.unwrap());
    }
    shutdown.cancel();
    within(supervisor).await.unwrap().unwrap();

    assert_eq!(
        healths(&seen, "db"),
        [
            ("state", Health::Up),
            ("beat", Health::Up),
            ("beat", Health::Up),
            ("state", Health::Maintenance),
            ("beat", Health::Maintenance),
            ("beat", Health::Maintenance),
            ("state", Health::Up),
            ("beat", Health::Up),
        ]
    );
    // Every beat is timed by the injected clock, not the system's.
    assert!(seen.iter().all(|e| !matches!(e, Event::Beat(b) if b.at < origin || b.at > at(150))));
}

/// A [`Repo`] whose monitors cannot be read.
struct Unreadable;

impl Repo for Unreadable {
    fn monitors(&self) -> impl Future<Output = valycheck_store::Result<Vec<Monitor>>> + Send {
        ready(Err(valycheck_store::Error::Unsupported("the store is down")))
    }

    fn monitor(
        &self,
        _: &MonitorId,
    ) -> impl Future<Output = valycheck_store::Result<Option<Monitor>>> + Send {
        ready(Ok(None))
    }

    fn state(
        &self,
        _: &MonitorId,
    ) -> impl Future<Output = valycheck_store::Result<Option<Health>>> + Send {
        ready(Ok(None))
    }

    fn states(
        &self,
    ) -> impl Future<Output = valycheck_store::Result<Vec<(MonitorId, Health)>>> + Send {
        ready(Ok(Vec::new()))
    }

    fn set_state(
        &self,
        _: &MonitorId,
        _: Health,
    ) -> impl Future<Output = valycheck_store::Result<()>> + Send {
        ready(Ok(()))
    }

    fn append_beat(&self, _: &Beat) -> impl Future<Output = valycheck_store::Result<()>> + Send {
        ready(Ok(()))
    }
}

#[tokio::test(start_paused = true)]
async fn monitors_that_cannot_be_loaded_end_the_scheduler_with_the_error() {
    let (calls, _calls) = mpsc::unbounded_channel();
    let script =
        Script { outcomes: Mutex::default(), calls, hang: false, in_flight: Arc::default() };
    // Never cancelled: the scheduler has to end on its own.
    let (scheduler, _handle) = Scheduler::new(Unreadable, script, CancellationToken::new());
    let ended = within(scheduler.run()).await;
    assert!(
        matches!(ended, Err(valycheck_store::Error::Unsupported("the store is down"))),
        "{ended:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_monitor_whose_health_cannot_be_read_runs_no_check_and_keeps_its_stored_health() {
    let repo = Arc::new(Memory::default());
    let id = MonitorId::new("a");
    repo.put(tcp("a", "a.test", 30, 0));
    repo.states.lock().unwrap().insert(id.clone(), Health::Paused);
    // The first read fails; the one after the backoff succeeds.
    *repo.state_failures.lock().unwrap() = 1;
    let (calls, mut ran) = mpsc::unbounded_channel();
    let script =
        Script { outcomes: Mutex::default(), calls, hang: false, in_flight: Arc::default() };
    let shutdown = CancellationToken::new();
    let (scheduler, handle) = Scheduler::new(repo.clone(), script, shutdown.clone());
    let mut events = handle.subscribe();
    let supervisor = tokio::spawn(scheduler.run());

    // The stored health, not an assumed one, is what the task starts from.
    let first = within(events.recv()).await.unwrap();
    assert_eq!(first, Event::State { monitor: id.clone(), health: Health::Paused });
    assert_eq!(repo.state_reads.load(Ordering::SeqCst), 2);
    // Paused: no check runs and no beat is stored, well past many intervals.
    tokio::time::sleep(Duration::from_secs(600)).await;
    assert!(ran.try_recv().is_err(), "a check ran for a paused monitor");
    assert!(drain(&mut events).is_empty(), "a paused monitor published an event");
    assert_eq!(repo.states.lock().unwrap().get(&id), Some(&Health::Paused));

    shutdown.cancel();
    within(supervisor).await.unwrap().unwrap();
}

#[tokio::test]
async fn a_file_monitor_that_could_not_be_stored_is_added_by_the_next_reload() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("valycheck.db")).await.unwrap();
    let path = dir.path().join("valycheck.toml");
    let (mut scheduler, handle) = Scheduler::new(store.clone(), Checks, CancellationToken::new());
    let mut current = FileConfig::default();
    std::fs::write(&path, FILE_V1).unwrap();
    reload(&mut current, &path, &store, &handle).await;
    queued(&mut scheduler);

    // A UI monitor holds the name c, so storing the file's c fails.
    let squatter = Monitor::new(valycheck_core::MonitorParts {
        id: MonitorId::new("ui-c"),
        name: "c".to_owned(),
        interval: "30s".parse().unwrap(),
        retries: 0,
        labels: Labels::new(),
        source: Source::Ui,
        badges: false,
        check: Check::Tcp(TcpCheck { host: "c.test".parse().unwrap(), port: 80 }),
    })
    .unwrap();
    store.insert_monitor(&squatter).await.unwrap();
    std::fs::write(&path, FILE_V2).unwrap();
    reload(&mut current, &path, &store, &handle).await;
    let first = queued(&mut scheduler);
    assert!(!first.iter().any(|c| matches!(c, Command::Add(_))), "{first:?}");
    // Kept out of the running config, so it is still to apply.
    assert!(current.monitors.iter().all(|m| m.name() != "c"));

    // The store takes it now: the same file again adds it.
    store.delete_monitor(&squatter.id).await.unwrap();
    reload(&mut current, &path, &store, &handle).await;
    let second = queued(&mut scheduler);
    assert!(matches!(second.as_slice(), [Command::Add(c)] if c.name() == "c"), "{second:?}");
    assert!(current.monitors.iter().any(|m| m.name() == "c"));
    store.close().await;
}

/// Waits for `id`'s next State event: its task has started.
async fn started(events: &mut broadcast::Receiver<Event>, id: &MonitorId) {
    loop {
        if let Event::State { monitor, .. } = events.recv().await.unwrap()
            && monitor == *id
        {
            return;
        }
    }
}

#[tokio::test]
async fn removing_a_running_monitor_returns_only_once_its_task_has_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("valycheck.db")).await.unwrap();
    let mut monitor = push("u", TOKEN, 30, None, 0);
    monitor.source = Source::Ui;
    store.insert_monitor(&monitor).await.unwrap();
    let u = monitor.id.clone();

    let (storing, mut storing_rx) = mpsc::unbounded_channel();
    let gate = Arc::new(Semaphore::new(0));
    let holding =
        Holding { store: store.clone(), gate: Arc::clone(&gate), storing, writes: Arc::default() };
    let (calls, _ran) = mpsc::unbounded_channel();
    let script =
        Script { outcomes: Mutex::default(), calls, hang: false, in_flight: Arc::default() };
    let shutdown = CancellationToken::new();
    let (scheduler, handle) = Scheduler::new(holding, script, shutdown.clone());
    let mut events = handle.subscribe();
    let supervisor = tokio::spawn(scheduler.run());
    timeout(Duration::from_secs(10), started(&mut events, &u)).await.expect("u never started");

    // u, up, is reported down: its task stores the beat, which the repo
    // holds in flight, and will publish the transition after it.
    let pushes = handle.pushes();
    pushes.push(TOKEN, down()).unwrap();
    timeout(Duration::from_secs(10), storing_rx.recv()).await.unwrap().unwrap();

    let remover = handle.clone();
    let id = u.clone();
    let removing =
        tokio::spawn(async move { valycheck_web::MonitorControl::remove(&remover, id).await });
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!removing.is_finished(), "remove returned while the task was still running");
    gate.add_permits(4);
    timeout(Duration::from_secs(10), removing)
        .await
        .expect("remove never returned")
        .unwrap()
        .unwrap();

    // The transition was published before remove returned, so an alert
    // resolved after it cannot be reopened by it; nothing comes after.
    let seen = drain(&mut events);
    assert!(
        seen.iter().any(|e| matches!(e, Event::Transition { monitor, transition }
            if *monitor == u && transition.to == Health::Down)),
        "{seen:?}"
    );
    assert!(pushes.push(TOKEN, down()).is_err(), "a removed monitor still takes pushes");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(drain(&mut events).is_empty(), "the removed monitor published after remove");

    shutdown.cancel();
    timeout(Duration::from_secs(10), supervisor).await.expect("timed out").unwrap().unwrap();
    store.close().await;
}
