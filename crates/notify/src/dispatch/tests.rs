use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

use serde::Deserialize;
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use valycheck_core::Health;

use valycheck_store::Error;

use super::*;
use crate::test_support::at;
use crate::{Alerting, NamedReceiver, RouteDef};

/// An in-memory [`AlertStore`] with the store's semantics.
#[derive(Debug, Default)]
struct Memory {
    alerts: Mutex<Vec<(MonitorId, Alert)>>,
    sends: Mutex<Vec<SendLog>>,
    /// The methods that fail, as a failing database would make them.
    failing: Mutex<BTreeSet<Fails>>,
}

/// A method of [`Memory`], to make it fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Fails {
    SaveAlert,
    OpenAlerts,
    LatestAlerts,
    RecordSend,
    LastSends,
}

impl Memory {
    /// A store whose `method` fails from the start.
    fn failing(method: Fails) -> Self {
        Self { failing: Mutex::new(BTreeSet::from([method])), ..Self::default() }
    }

    /// Makes `method` fail from now on.
    fn fail(&self, method: Fails) {
        self.failing.lock().unwrap().insert(method);
    }

    /// The store's error when `method` is made to fail.
    fn check(&self, method: Fails) -> valycheck_store::Result<()> {
        if self.failing.lock().unwrap().contains(&method) {
            return Err(Error::Unsupported("the test store is failing"));
        }
        Ok(())
    }
}

#[allow(clippy::unused_async_trait_impl, reason = "the trait's futures, ready at once")]
impl AlertStore for Arc<Memory> {
    async fn save_alert(&self, monitor: &MonitorId, alert: &Alert) -> valycheck_store::Result<()> {
        self.check(Fails::SaveAlert)?;
        let mut alerts = self.alerts.lock().unwrap();
        let same = |a: &Alert| {
            a.fingerprint() == alert.fingerprint() && a.started_at() == alert.started_at()
        };
        match alerts.iter_mut().find(|(_, a)| same(a)) {
            Some((_, stored)) if stored.state() == AlertState::Firing => *stored = alert.clone(),
            Some(_) => {}
            None => alerts.push((monitor.clone(), alert.clone())),
        }
        drop(alerts);
        Ok(())
    }

    async fn open_alerts(&self) -> valycheck_store::Result<Vec<(MonitorId, Alert)>> {
        self.check(Fails::OpenAlerts)?;
        let alerts = self.alerts.lock().unwrap();
        Ok(alerts.iter().filter(|(_, a)| a.state() == AlertState::Firing).cloned().collect())
    }

    async fn latest_alerts(
        &self,
        fingerprints: &[Fingerprint],
    ) -> valycheck_store::Result<Vec<(MonitorId, Alert)>> {
        self.check(Fails::LatestAlerts)?;
        let alerts = self.alerts.lock().unwrap();
        Ok(fingerprints
            .iter()
            .filter_map(|fp| {
                alerts
                    .iter()
                    .filter(|(_, a)| a.fingerprint() == *fp)
                    .max_by_key(|(_, a)| a.started_at())
            })
            .cloned()
            .collect())
    }

    async fn record_send(&self, send: &SendLog) -> valycheck_store::Result<()> {
        self.check(Fails::RecordSend)?;
        self.sends.lock().unwrap().push(send.clone());
        Ok(())
    }

    async fn last_sends(&self) -> valycheck_store::Result<Vec<SendLog>> {
        self.check(Fails::LastSends)?;
        let mut last: BTreeMap<(String, GroupKey), SendLog> = BTreeMap::new();
        for send in self.sends.lock().unwrap().iter().filter(|s| s.error.is_none()) {
            last.insert((send.receiver.clone(), send.group_key.clone()), send.clone());
        }
        Ok(last.into_values().filter(|s| !s.firing.is_empty()).collect())
    }
}

/// A [`Notifier`] that records what it is sent, and when.
#[derive(Debug, Default)]
struct Recorder {
    sent: Mutex<Vec<(Instant, Notification)>>,
    failing: AtomicBool,
}

#[allow(clippy::unused_async_trait_impl, reason = "the trait's future, ready at once")]
impl Notifier for Arc<Recorder> {
    async fn notify(&self, notification: &Notification) -> Result<(), SendError> {
        if self.failing.load(Ordering::SeqCst) {
            return Err(SendError::Transport("connection refused".to_owned()));
        }
        self.sent.lock().unwrap().push((Instant::now(), notification.clone()));
        Ok(())
    }
}

impl Recorder {
    /// What was sent: the second after `start` it was sent at, its status,
    /// and the monitors in it.
    fn sent_since(&self, start: Instant) -> Vec<(u64, AlertState, Vec<String>)> {
        let sent = self.sent.lock().unwrap();
        sent.iter()
            .map(|(at, n)| {
                let monitors = n.alerts.iter().map(|a| a.labels()["monitor"].clone()).collect();
                (at.duration_since(start).as_secs(), n.status(), monitors)
            })
            .collect()
    }
}

fn routes(toml: &str) -> RouteTree {
    #[derive(Deserialize)]
    struct File {
        receiver: Vec<NamedReceiver>,
        route: Vec<RouteDef>,
    }
    let file: File = toml::from_str(toml).unwrap();
    Alerting::new(file.receiver, file.route).unwrap().routes().clone()
}

const RECEIVER: &str = "[[receiver]]\nname = \"pager\"\nwebhook = { url = \"http://hook\" }\n";

/// One route to `pager` with the given extra settings.
fn route(settings: &str) -> RouteTree {
    routes(&format!("{RECEIVER}[[route]]\nreceiver = \"pager\"\n{settings}"))
}

fn monitor(name: &str, team: &str) -> Monitor {
    let toml = format!(
        "name = \"{name}\"\ninterval = \"30s\"\nlabels = {{ team = \"{team}\" }}\n\
         check = {{ tcp = {{ host = \"h\", port = 1 }} }}"
    );
    toml::from_str(&toml).unwrap()
}

fn origin() -> Timestamp {
    at(0)
}

/// A running dispatcher and what it talks to.
struct Harness {
    handle: DispatchHandle,
    cancel: CancellationToken,
    task: JoinHandle<()>,
    recorder: Arc<Recorder>,
    store: Arc<Memory>,
    clock: Clock,
    start: Instant,
}

impl Harness {
    fn start(routes: RouteTree, store: Arc<Memory>, origin: Timestamp) -> Self {
        Self::muting(routes, store, origin, watch::channel(Windows::default()).1)
    }

    /// As [`Harness::start`], muting by the windows `maintenance` holds.
    fn muting(
        routes: RouteTree,
        store: Arc<Memory>,
        origin: Timestamp,
        maintenance: watch::Receiver<Windows>,
    ) -> Self {
        Self::through(routes, store, origin, maintenance, |recorder| recorder)
    }

    /// As [`Harness::start`], muting by the windows `maintenance` holds and
    /// sending through the [`Notifier`] `build` makes of the [`Recorder`];
    /// what reaches that recorder is what [`Harness::sent`] lists.
    fn through<N: Notifier>(
        routes: RouteTree,
        store: Arc<Memory>,
        origin: Timestamp,
        maintenance: watch::Receiver<Windows>,
        build: impl FnOnce(Arc<Recorder>) -> N,
    ) -> Self {
        let recorder = Arc::new(Recorder::default());
        let notifier = build(Arc::clone(&recorder));
        let clock = Clock::starting_at(origin);
        let cancel = CancellationToken::new();
        let (dispatcher, handle) =
            Dispatcher::new(routes, store.clone(), notifier, clock, cancel.clone());
        let task = tokio::spawn(dispatcher.with_maintenance(maintenance).run());
        Self { handle, cancel, task, recorder, store, clock, start: Instant::now() }
    }

    async fn go(&self, monitor: &Monitor, from: Health, to: Health) {
        let transition = Transition { from, to, at: self.clock.now() };
        self.handle.transition(monitor, transition).await.unwrap();
    }

    async fn down(&self, monitor: &Monitor) {
        self.go(monitor, Health::Up, Health::Down).await;
    }

    async fn up(&self, monitor: &Monitor) {
        self.go(monitor, Health::Down, Health::Up).await;
    }

    /// Moves the paused clock to `secs` after the start. Nothing runs
    /// concurrently with the dispatcher, so it has handled everything due
    /// before then.
    async fn until(&self, secs: u64) {
        tokio::time::sleep_until(self.start.checked_add(Duration::from_secs(secs)).unwrap()).await;
    }

    /// What was sent: the second after the start it was sent at, its
    /// status, and the monitors in it.
    fn sent(&self) -> Vec<(u64, AlertState, Vec<String>)> {
        self.recorder.sent_since(self.start)
    }

    async fn stop(self) -> Arc<Memory> {
        self.cancel.cancel();
        self.task.await.unwrap();
        self.store
    }
}

use AlertState::{Firing, Resolved};

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|&n| n.to_owned()).collect()
}

#[tokio::test(start_paused = true)]
async fn fires_once_and_resolves_once() {
    let h = Harness::start(route("group_wait = \"10s\""), Arc::default(), origin());
    let api = monitor("api", "core");
    h.down(&api).await;
    h.until(9).await;
    assert_eq!(h.sent(), []);
    h.until(11).await;
    assert_eq!(h.sent(), [(10, Firing, names(&["api"]))]);
    // A second down, as after a pending blip, fires nothing new.
    h.go(&api, Health::Pending { attempt: 1 }, Health::Down).await;
    h.until(3600).await;
    assert_eq!(h.sent().len(), 1);

    h.up(&api).await;
    // The group flushes every 5 minutes from its first flush at 10s.
    h.until(3611).await;
    assert_eq!(h.sent()[1], (3610, Resolved, names(&["api"])));
    h.up(&api).await;
    h.until(6 * 3600).await;
    assert_eq!(h.sent().len(), 2);
    let store = h.stop().await;
    let alerts = store.alerts.lock().unwrap();
    assert_eq!(alerts.len(), 1);
    assert_eq!(alerts[0].1.ended_at(), Some(later(origin(), Duration::from_secs(3600))));
}

#[tokio::test(start_paused = true)]
async fn repeats_on_schedule_while_firing() {
    let h = Harness::start(
        route("group_wait = \"1s\"\ngroup_interval = \"10s\"\nrepeat = \"1m\""),
        Arc::default(),
        origin(),
    );
    let api = monitor("api", "core");
    h.down(&api).await;
    h.until(200).await;
    // Flushes at 1, 11, 21, ...; a repeat is due once a minute has passed.
    let at: Vec<u64> = h.sent().iter().map(|s| s.0).collect();
    assert_eq!(at, [1, 61, 121, 181]);
    h.up(&api).await;
    h.until(400).await;
    let last = h.sent().pop().unwrap();
    assert_eq!(last, (201, Resolved, names(&["api"])));
    assert_eq!(h.sent().len(), 5);
}

#[tokio::test(start_paused = true)]
async fn grouped_alerts_batch() {
    let h = Harness::start(
        route("group_by = [\"team\"]\ngroup_wait = \"30s\"\ngroup_interval = \"1m\""),
        Arc::default(),
        origin(),
    );
    let (api, db, web, other) = (
        monitor("api", "core"),
        monitor("db", "core"),
        monitor("web", "core"),
        monitor("x", "ops"),
    );
    h.down(&api).await;
    h.until(5).await;
    h.down(&db).await;
    h.down(&other).await;
    h.until(40).await;
    // One per team: core's waited from api's start, ops' from its own.
    assert_eq!(h.sent(), [(30, Firing, names(&["api", "db"])), (35, Firing, names(&["x"]))]);
    h.down(&web).await;
    h.up(&db).await;
    h.until(100).await;
    assert_eq!(h.sent()[2], (90, Firing, names(&["api", "db", "web"])));
    let sent = h.recorder.sent.lock().unwrap()[2].1.clone();
    let states: Vec<AlertState> = sent.alerts.iter().map(Alert::state).collect();
    assert_eq!(states, [Firing, Resolved, Firing]);
    h.until(300).await;
    // db's resolution was sent, so it left the group.
    assert_eq!(h.sent().len(), 3);
}

#[tokio::test(start_paused = true)]
async fn a_restart_does_not_notify_again() {
    let tree = route("group_wait = \"10s\"\ngroup_interval = \"1m\"\nrepeat = \"1h\"");
    let api = monitor("api", "core");
    let h = Harness::start(tree.clone(), Arc::default(), origin());
    h.down(&api).await;
    h.until(20).await;
    assert_eq!(h.sent(), [(10, Firing, names(&["api"]))]);
    let restarted_at = h.clock.now();
    let store = h.stop().await;

    // Back 30 minutes later: the alert is still open and already notified.
    let h = Harness::start(tree, store, later(restarted_at, Duration::from_mins(30)));
    h.until(25 * 60).await;
    assert_eq!(h.sent(), []);
    // The repeat is due an hour after the first send (10s in, 30m20s
    // before this start); the restored group flushes every minute from 0.
    h.until(30 * 60 + 1).await;
    assert_eq!(h.sent(), [(30 * 60, Firing, names(&["api"]))]);
    // The restored alert resolves on the monitor's next transition.
    h.up(&api).await;
    h.until(31 * 60 + 1).await;
    assert_eq!(h.sent()[1], (31 * 60, Resolved, names(&["api"])));
}

#[tokio::test(start_paused = true)]
async fn a_resolution_pending_at_a_restart_is_sent_once() {
    let tree = route("group_wait = \"10s\"\ngroup_interval = \"1m\"");
    let api = monitor("api", "core");
    let h = Harness::start(tree.clone(), Arc::default(), origin());
    h.down(&api).await;
    h.until(20).await;
    h.up(&api).await;
    h.until(30).await;
    assert_eq!(h.sent().len(), 1);
    let store = h.stop().await;

    let h = Harness::start(tree.clone(), store, later(origin(), Duration::from_mins(5)));
    h.until(1).await;
    assert_eq!(h.sent(), [(0, Resolved, names(&["api"]))]);
    let store = h.stop().await;

    let h = Harness::start(tree, store, later(origin(), Duration::from_mins(10)));
    h.until(3600).await;
    assert_eq!(h.sent(), []);
}

#[tokio::test(start_paused = true)]
async fn resolve_ends_the_open_alert_of_a_paused_monitor() {
    let h = Harness::start(
        route("group_wait = \"10s\"\ngroup_interval = \"1m\""),
        Arc::default(),
        origin(),
    );
    let api = monitor("api", "core");
    h.down(&api).await;
    h.until(20).await;
    // Paused: no transition, so the caller resolves.
    h.handle.resolve(&api.id, h.clock.now()).await.unwrap();
    h.handle.resolve(&monitor("db", "core").id, h.clock.now()).await.unwrap();
    h.until(80).await;
    assert_eq!(h.sent(), [(10, Firing, names(&["api"])), (70, Resolved, names(&["api"]))]);
    // Back from paused, it starts from up: going down fires a new alert.
    h.down(&api).await;
    h.until(200).await;
    assert_eq!(h.sent().len(), 3);
}

#[tokio::test(start_paused = true)]
async fn new_routes_regroup_open_alerts_without_notifying_again() {
    let two = "[[receiver]]\nname = \"pager\"\nwebhook = { url = \"http://hook\" }\n\
               [[receiver]]\nname = \"chat\"\nwebhook = { url = \"http://chat\" }\n";
    let to = |receiver: &str| {
        routes(&format!(
            "{two}[[route]]\nreceiver = \"{receiver}\"\ngroup_wait = \"10s\"\ngroup_interval = \"1m\""
        ))
    };
    let h = Harness::start(to("pager"), Arc::default(), origin());
    let api = monitor("api", "core");
    h.down(&api).await;
    h.until(20).await;
    // The same routes again: the group keeps its log and stays quiet.
    h.handle.set_routes(to("pager")).await.unwrap();
    h.until(100).await;
    // Routed elsewhere: the new receiver hears about the open alert at once,
    // and about its resolution; the old one hears nothing more.
    h.handle.set_routes(to("chat")).await.unwrap();
    h.until(101).await;
    h.up(&api).await;
    h.until(200).await;
    let receivers: Vec<(u64, AlertState, String)> = {
        let sent = h.recorder.sent.lock().unwrap();
        sent.iter()
            .map(|(at, n)| (at.duration_since(h.start).as_secs(), n.status(), n.receiver.clone()))
            .collect()
    };
    assert_eq!(
        receivers,
        [
            (10, Firing, "pager".to_owned()),
            (100, Firing, "chat".to_owned()),
            (160, Resolved, "chat".to_owned()),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn a_failed_send_is_logged_and_retried() {
    let h = Harness::start(
        route("group_wait = \"10s\"\ngroup_interval = \"1m\""),
        Arc::default(),
        origin(),
    );
    h.recorder.failing.store(true, Ordering::SeqCst);
    h.down(&monitor("api", "core")).await;
    h.until(20).await;
    h.recorder.failing.store(false, Ordering::SeqCst);
    h.until(200).await;
    assert_eq!(h.sent(), [(70, Firing, names(&["api"]))]);
    let store = h.stop().await;
    let errors: Vec<Option<String>> =
        store.sends.lock().unwrap().iter().map(|s| s.error.clone()).collect();
    assert_eq!(errors, [Some("connection refused".to_owned()), None]);
}

#[tokio::test(start_paused = true)]
async fn a_failed_save_keeps_the_alert_grouped_and_open_in_memory() {
    let store = Arc::new(Memory::failing(Fails::SaveAlert));
    let h = Harness::start(
        route("group_wait = \"10s\"\ngroup_interval = \"1m\""),
        store.clone(),
        origin(),
    );
    let api = monitor("api", "core");
    h.down(&api).await;
    h.until(20).await;
    assert_eq!(h.sent(), [(10, Firing, names(&["api"]))]);
    assert_eq!(store.alerts.lock().unwrap().len(), 0);
    // Open in memory, so its transition from down resolves it.
    h.up(&api).await;
    h.until(80).await;
    assert_eq!(h.sent()[1], (70, Resolved, names(&["api"])));
    h.stop().await;
}

#[tokio::test(start_paused = true)]
async fn a_failed_open_alerts_starts_with_none_and_still_alerts_on_a_new_transition() {
    let api = monitor("api", "core");
    let store = Arc::new(Memory {
        alerts: Mutex::new(vec![(api.id.clone(), Alert::firing(&api, origin()))]),
        ..Memory::failing(Fails::OpenAlerts)
    });
    // The stored alert started five minutes ago, so restored it would flush at once.
    let h = Harness::start(
        route("group_wait = \"10s\""),
        store,
        later(origin(), Duration::from_mins(5)),
    );
    h.until(60).await;
    assert_eq!(h.sent(), []);
    h.down(&monitor("db", "core")).await;
    h.until(71).await;
    assert_eq!(h.sent(), [(70, Firing, names(&["db"]))]);
    h.stop().await;
}

#[tokio::test(start_paused = true)]
async fn a_failed_latest_alerts_sends_no_resolution() {
    let tree = route("group_wait = \"10s\"\ngroup_interval = \"1m\"");
    let api = monitor("api", "core");
    let h = Harness::start(tree.clone(), Arc::default(), origin());
    h.down(&api).await;
    h.until(20).await;
    h.up(&api).await;
    h.until(30).await;
    assert_eq!(h.sent().len(), 1);
    let store = h.stop().await;
    // The receiver was told the alert fires, and waits to hear it resolved.
    store.fail(Fails::LatestAlerts);
    let h = Harness::start(tree, store, later(origin(), Duration::from_mins(5)));
    h.until(3600).await;
    assert_eq!(h.sent(), []);
    h.stop().await;
}

#[tokio::test(start_paused = true)]
async fn a_failed_record_send_is_not_repeated_till_a_restart() {
    let store = Arc::new(Memory::failing(Fails::RecordSend));
    let tree = route("group_wait = \"10s\"\ngroup_interval = \"1m\"\nrepeat = \"1h\"");
    let api = monitor("api", "core");
    let h = Harness::start(tree.clone(), store.clone(), origin());
    h.down(&api).await;
    // Kept in memory: no repeat before the hour a repeat is due.
    h.until(3600).await;
    assert_eq!(h.sent(), [(10, Firing, names(&["api"]))]);
    let restarted_at = h.clock.now();
    h.stop().await;
    // The store has no send to restore, so the restarted dispatcher notifies again.
    let h = Harness::start(tree, store, later(restarted_at, Duration::from_mins(5)));
    h.until(1).await;
    assert_eq!(h.sent(), [(0, Firing, names(&["api"]))]);
    h.stop().await;
}

#[tokio::test(start_paused = true)]
async fn a_failed_last_sends_notifies_every_firing_group_again() {
    let tree = route("group_wait = \"10s\"\ngroup_interval = \"1m\"\nrepeat = \"1h\"");
    let api = monitor("api", "core");
    let h = Harness::start(tree.clone(), Arc::default(), origin());
    h.down(&api).await;
    h.until(20).await;
    assert_eq!(h.sent(), [(10, Firing, names(&["api"]))]);
    let restarted_at = h.clock.now();
    let store = h.stop().await;
    store.fail(Fails::LastSends);
    let h = Harness::start(tree, store, later(restarted_at, Duration::from_mins(5)));
    h.until(1).await;
    assert_eq!(h.sent(), [(0, Firing, names(&["api"]))]);
    h.stop().await;
}

#[tokio::test(start_paused = true)]
async fn a_dropped_last_handle_still_flushes_the_groups_due_afterwards() {
    let h = Harness::start(route("group_wait = \"10s\""), Arc::default(), origin());
    let api = monitor("api", "core");
    h.down(&api).await;
    h.until(5).await;
    let db = monitor("db", "core");
    h.down(&db).await;
    // The last handle goes while both groups still wait.
    let Harness { handle, cancel, task, recorder, start, .. } = h;
    drop(handle);
    // Under the paused clock a dispatcher that stopped here would send nothing.
    let until =
        |secs| tokio::time::sleep_until(start.checked_add(Duration::from_secs(secs)).unwrap());
    until(11).await;
    assert_eq!(recorder.sent_since(start), [(10, Firing, names(&["api"]))]);
    until(16).await;
    assert_eq!(
        recorder.sent_since(start),
        [(10, Firing, names(&["api"])), (15, Firing, names(&["db"]))]
    );
    cancel.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn a_stopped_dispatcher_refuses_the_handle_with_its_display_text() {
    let h = Harness::start(route(""), Arc::default(), origin());
    h.cancel.cancel();
    h.task.await.unwrap();
    let stopped = h
        .handle
        .transition(
            &monitor("api", "core"),
            Transition { from: Health::Up, to: Health::Down, at: h.clock.now() },
        )
        .await;
    assert_eq!(stopped, Err(Stopped));
    assert_eq!(stopped.unwrap_err().to_string(), "the dispatcher has stopped");
    let monitor = monitor("api", "core");
    assert_eq!(h.handle.resolve(&monitor.id, h.clock.now()).await, Err(Stopped));
    assert_eq!(h.handle.set_routes(route("")).await, Err(Stopped));
}

#[tokio::test(start_paused = true)]
async fn an_alert_no_route_matches_is_stored_but_not_sent() {
    let h = Harness::start(route("match = { team = \"ops\" }"), Arc::default(), origin());
    h.down(&monitor("api", "core")).await;
    h.until(3600).await;
    assert_eq!(h.sent(), []);
    assert_eq!(h.stop().await.alerts.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn the_store_keeps_what_the_dispatcher_restores() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("valycheck.db")).await.unwrap();
    let api = monitor("api", "core");
    store.insert_monitor(&api).await.unwrap();
    let mut alert = Alert::firing(&api, origin());
    AlertStore::save_alert(&store, &api.id, &alert).await.unwrap();
    assert_eq!(AlertStore::open_alerts(&store).await.unwrap(), [(api.id.clone(), alert.clone())]);
    alert.resolve(later(origin(), Duration::from_secs(60)));
    AlertStore::save_alert(&store, &api.id, &alert).await.unwrap();
    assert_eq!(AlertStore::open_alerts(&store).await.unwrap(), []);
    let latest = AlertStore::latest_alerts(&store, &[alert.fingerprint()]).await.unwrap();
    assert_eq!(latest, [(api.id.clone(), alert.clone())]);

    let send = SendLog {
        receiver: "pager".into(),
        group_key: GroupKey::from_stored(r#"1:{monitor="api"}"#.into()),
        at: origin(),
        firing: BTreeSet::from([alert.fingerprint()]),
        resolved: BTreeSet::new(),
        error: None,
    };
    AlertStore::record_send(&store, &send).await.unwrap();
    assert_eq!(AlertStore::last_sends(&store).await.unwrap(), [send]);
}

#[tokio::test(start_paused = true)]
async fn an_alert_firing_in_a_maintenance_window_is_muted() {
    let recorder = Arc::new(Recorder::default());
    let clock = Clock::starting_at(origin());
    let cancel = CancellationToken::new();
    let end = later(origin(), Duration::from_secs(600));
    let window =
        crate::Window::once("db upgrade", vec!["team = db".parse().unwrap()], origin(), end)
            .unwrap();
    let (windows, maintenance) = watch::channel(std::iter::once(window).collect::<Windows>());
    let (dispatcher, handle) = Dispatcher::new(
        route("group_wait = \"10s\""),
        Arc::new(Memory::default()),
        recorder.clone(),
        clock,
        cancel.clone(),
    );
    let task = tokio::spawn(dispatcher.with_maintenance(maintenance).run());
    let start = Instant::now();
    let until =
        |secs| tokio::time::sleep_until(start.checked_add(Duration::from_secs(secs)).unwrap());
    let go = async |monitor: &Monitor, from, to| {
        handle.transition(monitor, Transition { from, to, at: clock.now() }).await.unwrap();
    };
    let (db, api) = (monitor("db", "db"), monitor("api", "core"));

    // In the window: the db alert is muted, the api one (not covered) is not.
    go(&db, Health::Up, Health::Down).await;
    go(&api, Health::Up, Health::Down).await;
    until(60).await;
    let sent = |recorder: &Recorder| -> Vec<(AlertState, String)> {
        let sent = recorder.sent.lock().unwrap();
        sent.iter()
            .flat_map(|(_, n)| n.alerts.iter().map(|a| (a.state(), a.labels()["monitor"].clone())))
            .collect()
    };
    assert_eq!(sent(&recorder), [(Firing, "api".to_owned())]);
    // Its resolution tells nobody: nobody heard it fire.
    go(&db, Health::Down, Health::Up).await;
    until(900).await;
    assert_eq!(sent(&recorder), [(Firing, "api".to_owned())]);

    // After the window, the same alert notifies again.
    go(&db, Health::Up, Health::Down).await;
    until(1000).await;
    assert_eq!(sent(&recorder).last(), Some(&(Firing, "db".to_owned())));
    drop(windows);
    cancel.cancel();
    task.await.unwrap();
}

/// Windows of one window covering team `db` for the first `secs` after
/// [`origin`].
fn db_window(secs: u64) -> Windows {
    let end = later(origin(), Duration::from_secs(secs));
    let matchers = vec!["team = db".parse().unwrap()];
    std::iter::once(crate::Window::once("db upgrade", matchers, origin(), end).unwrap()).collect()
}

#[tokio::test(start_paused = true)]
async fn a_muted_alert_still_firing_after_the_window_notifies() {
    let (windows, maintenance) = watch::channel(db_window(600));
    let h = Harness::muting(route("group_wait = \"10s\""), Arc::default(), origin(), maintenance);
    let db = monitor("db", "db");
    h.down(&db).await;
    h.until(599).await;
    assert_eq!(h.sent(), []);
    // Still down, with no transition: grouped once the window is over.
    h.until(661).await;
    assert_eq!(h.sent(), [(600, Firing, names(&["db"]))]);
    drop(windows);
    h.stop().await;
}

#[tokio::test(start_paused = true)]
async fn a_muted_resolution_stays_out_of_a_shared_group() {
    let (windows, maintenance) = watch::channel(db_window(600));
    let tree = route("group_by = [\"alertname\"]\ngroup_wait = \"10s\"\ngroup_interval = \"1m\"");
    let h = Harness::muting(tree, Arc::default(), origin(), maintenance);
    let (db, api) = (monitor("db", "db"), monitor("api", "core"));
    h.down(&api).await;
    h.until(20).await;
    assert_eq!(h.sent(), [(10, Firing, names(&["api"]))]);
    // db fires and resolves in the window: api's group never hears of it.
    h.down(&db).await;
    h.until(30).await;
    h.up(&db).await;
    h.until(900).await;
    assert_eq!(h.sent(), [(10, Firing, names(&["api"]))]);
    drop(windows);
    h.stop().await;
}

/// A [`Notifier`] whose sends never finish; it signals each one started
/// and counts them.
#[derive(Debug, Default)]
struct Hanging(Notify, AtomicUsize);

impl Notifier for Arc<Hanging> {
    async fn notify(&self, _: &Notification) -> Result<(), SendError> {
        self.1.fetch_add(1, Ordering::SeqCst);
        self.0.notify_one();
        std::future::pending().await
    }
}

/// How long a step that should take no time may take. Under the paused
/// clock the second passes at once when nothing else is left to run, so a
/// wait that would never end fails here instead of hanging.
const A_SECOND: Duration = Duration::from_secs(1);

/// A [`Notifier`] whose send to the receiver `hangs` never finishes and
/// signals when it starts; every other receiver's is recorded, as a
/// [`Recorder`] would.
struct Staller {
    hangs: String,
    started: Arc<Notify>,
    recorder: Arc<Recorder>,
}

impl Notifier for Arc<Staller> {
    async fn notify(&self, notification: &Notification) -> Result<(), SendError> {
        if notification.receiver != self.hangs {
            return self.recorder.notify(notification).await;
        }
        self.started.notify_one();
        std::future::pending().await
    }
}

#[tokio::test(start_paused = true)]
async fn cancelling_abandons_a_send_in_flight() {
    let store = Arc::new(Memory::default());
    let notifier = Arc::new(Hanging::default());
    let cancel = CancellationToken::new();
    let clock = Clock::starting_at(origin());
    let (dispatcher, handle) = Dispatcher::new(
        route("group_wait = \"10s\""),
        store.clone(),
        notifier.clone(),
        clock,
        cancel.clone(),
    );
    let task = tokio::spawn(dispatcher.run());
    let down = Transition { from: Health::Up, to: Health::Down, at: clock.now() };
    handle.transition(&monitor("api", "core"), down).await.unwrap();
    notifier.0.notified().await;
    cancel.cancel();
    // Under the paused clock a run that never returned would time out here.
    tokio::time::timeout(Duration::from_secs(1), task).await.unwrap().unwrap();
    // Abandoned, so not logged as a send, failed or not.
    assert_eq!(store.sends.lock().unwrap().len(), 0);
}

#[tokio::test(start_paused = true)]
async fn cancelling_abandons_every_send_in_flight_unlogged() {
    let two = "[[receiver]]\nname = \"pager\"\nwebhook = { url = \"http://hook\" }\n\
               [[receiver]]\nname = \"chat\"\nwebhook = { url = \"http://chat\" }\n";
    // Two receivers, so both groups are sent at once.
    let tree = routes(&format!(
        "{two}[[route]]\nmatch = {{ team = \"db\" }}\nreceiver = \"pager\"\ngroup_wait = \"10s\"\n\
         [[route]]\nreceiver = \"chat\"\ngroup_wait = \"10s\""
    ));
    let store = Arc::new(Memory::default());
    let notifier = Arc::new(Hanging::default());
    let cancel = CancellationToken::new();
    let clock = Clock::starting_at(origin());
    let (dispatcher, handle) =
        Dispatcher::new(tree, store.clone(), notifier.clone(), clock, cancel.clone());
    let task = tokio::spawn(dispatcher.run());
    let down = |at: Timestamp| Transition { from: Health::Up, to: Health::Down, at };
    handle.transition(&monitor("db", "db"), down(clock.now())).await.unwrap();
    handle.transition(&monitor("api", "core"), down(clock.now())).await.unwrap();
    // Both sends are open together: the second starts in the same flush as the first.
    notifier.0.notified().await;
    tokio::time::timeout(A_SECOND, async {
        while notifier.1.load(Ordering::SeqCst) < 2 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(notifier.1.load(Ordering::SeqCst), 2);
    cancel.cancel();
    tokio::time::timeout(A_SECOND, task).await.unwrap().unwrap();
    // Neither is logged as a send, failed or not.
    assert_eq!(store.sends.lock().unwrap().len(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_receiver_that_never_answers_delays_only_its_own_groups() {
    let two = "[[receiver]]\nname = \"dead\"\nwebhook = { url = \"http://dead\" }\n\
               [[receiver]]\nname = \"ok\"\nwebhook = { url = \"http://ok\" }\n";
    let timing = "group_wait = \"10s\"\ngroup_interval = \"1m\"";
    // dead's group sorts first, so one flush at a time would reach ok only
    // once dead's send ended.
    let tree = routes(&format!(
        "{two}[[route]]\nmatch = {{ team = \"db\" }}\nreceiver = \"dead\"\n{timing}\n\
         [[route]]\nmatch = {{ team = \"core\" }}\nreceiver = \"ok\"\n{timing}"
    ));
    let started = Arc::new(Notify::new());
    let maintenance = watch::channel(Windows::default()).1;
    let h = Harness::through(tree, Arc::default(), origin(), maintenance, |recorder| {
        Arc::new(Staller { hangs: "dead".into(), started: Arc::clone(&started), recorder })
    });
    h.down(&monitor("db", "db")).await;
    let api = monitor("api", "core");
    h.down(&api).await;
    h.until(11).await;
    assert_eq!(h.sent(), [(10, Firing, names(&["api"]))]);
    // dead's send has started, and never ends: it is open still.
    tokio::time::timeout(A_SECOND, started.notified()).await.unwrap();
    // ok keeps hearing about its group.
    h.up(&api).await;
    h.until(71).await;
    assert_eq!(h.sent(), [(10, Firing, names(&["api"])), (70, Resolved, names(&["api"]))]);
    h.stop().await;
}

#[tokio::test(start_paused = true)]
async fn input_is_handled_while_a_send_is_open() {
    let notifier = Arc::new(Hanging::default());
    let store = Arc::new(Memory::default());
    let cancel = CancellationToken::new();
    let clock = Clock::starting_at(origin());
    let (dispatcher, handle) = Dispatcher::new(
        route("group_wait = \"10s\"\ngroup_interval = \"1m\""),
        store.clone(),
        notifier.clone(),
        clock,
        cancel.clone(),
    );
    let task = tokio::spawn(dispatcher.run());
    let down = |at: Timestamp| Transition { from: Health::Up, to: Health::Down, at };
    handle.transition(&monitor("api", "core"), down(clock.now())).await.unwrap();
    // pager's send is open from now on.
    notifier.0.notified().await;
    // Another monitor's transition and resolve do not wait for it.
    let db = monitor("db", "core");
    let step = handle.transition(&db, down(clock.now()));
    tokio::time::timeout(A_SECOND, step).await.unwrap().unwrap();
    let step = handle.resolve(&db.id, clock.now());
    tokio::time::timeout(A_SECOND, step).await.unwrap().unwrap();
    // One send at a time per receiver: db's group, due while the first is
    // open, is not started.
    tokio::time::advance(Duration::from_secs(3600)).await;
    tokio::task::yield_now().await;
    assert_eq!(notifier.1.load(Ordering::SeqCst), 1);
    cancel.cancel();
    tokio::time::timeout(A_SECOND, task).await.unwrap().unwrap();
    assert_eq!(store.sends.lock().unwrap().len(), 0);
}

/// A dispatcher on `routes`, not running: the tests drive it by hand.
fn idle(routes: RouteTree) -> Dispatcher<Arc<Memory>, Arc<Recorder>> {
    let clock = Clock::starting_at(origin());
    let parts = (Arc::default(), Arc::default(), clock, CancellationToken::new());
    Dispatcher::new(routes, parts.0, parts.1, parts.2, parts.3).0
}

impl Dispatcher<Arc<Memory>, Arc<Recorder>> {
    async fn go(&mut self, monitor: &Monitor, from: Health, to: Health) {
        let transition = Transition { from, to, at: self.clock.now() };
        self.handle(Input::Transition(Box::new(monitor.clone()), transition)).await;
    }

    /// Lets `secs` pass, flushes what is due and handles the reports of
    /// the sends that ended.
    async fn after(&mut self, secs: u64) {
        tokio::time::advance(Duration::from_secs(secs)).await;
        self.flush_due();
        self.settle().await;
    }

    /// Handles the reports of the sends in flight until none is left. They
    /// end at once here; the bound only turns a send that never ends into a
    /// failure instead of a hang.
    async fn settle(&mut self) {
        let settled = async {
            while !self.busy.is_empty() {
                let Some(report) = self.reports.recv().await else {
                    break;
                };
                self.finish(report).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(60), settled).await.expect("a send never ended");
    }

    fn logged(&self) -> Vec<String> {
        self.last.keys().map(|(receiver, _)| receiver.clone()).collect()
    }
}

#[tokio::test(start_paused = true)]
async fn a_finished_group_leaves_no_log_entry() {
    let mut d = idle(route("group_wait = \"10s\"\ngroup_interval = \"1m\""));
    let api = monitor("api", "core");
    d.go(&api, Health::Up, Health::Down).await;
    d.after(10).await;
    assert_eq!(d.logged(), ["pager"]);
    d.go(&api, Health::Down, Health::Up).await;
    d.after(60).await;
    assert_eq!(d.notifier.sent.lock().unwrap().len(), 2);
    assert_eq!(d.groups.next_due(&BTreeSet::new()), None);
    assert_eq!(d.logged(), Vec::<String>::new());
}

#[tokio::test(start_paused = true)]
async fn new_routes_drop_the_log_of_groups_they_no_longer_give() {
    let two = "[[receiver]]\nname = \"pager\"\nwebhook = { url = \"http://hook\" }\n\
               [[receiver]]\nname = \"chat\"\nwebhook = { url = \"http://chat\" }\n";
    let to = |receiver: &str| {
        routes(&format!("{two}[[route]]\nreceiver = \"{receiver}\"\ngroup_wait = \"10s\""))
    };
    let mut d = idle(to("pager"));
    d.go(&monitor("api", "core"), Health::Up, Health::Down).await;
    d.after(10).await;
    // The same routes keep the log, so the group is not notified again.
    d.regroup(to("pager"));
    assert_eq!(d.logged(), ["pager"]);
    d.after(3600).await;
    assert_eq!(d.notifier.sent.lock().unwrap().len(), 1);
    d.regroup(to("chat"));
    assert_eq!(d.logged(), Vec::<String>::new());
}

#[tokio::test(start_paused = true)]
async fn a_route_inserted_above_keeps_the_groups_log() {
    let two = "[[receiver]]\nname = \"pager\"\nwebhook = { url = \"http://hook\" }\n\
               [[receiver]]\nname = \"chat\"\nwebhook = { url = \"http://chat\" }\n";
    let timing = "group_wait = \"10s\"\ngroup_interval = \"1m\"";
    let tree =
        |above: &str| routes(&format!("{two}{above}[[route]]\nreceiver = \"pager\"\n{timing}"));
    let h = Harness::start(tree(""), Arc::default(), origin());
    let api = monitor("api", "core");
    h.down(&api).await;
    h.until(20).await;
    assert_eq!(h.sent(), [(10, Firing, names(&["api"]))]);
    // A route for another team above pager's: api still goes to pager,
    // which is not told again, and keeps telling its resolutions once.
    let above = format!("[[route]]\nmatch = {{ team = \"db\" }}\nreceiver = \"chat\"\n{timing}\n");
    h.handle.set_routes(tree(&above)).await.unwrap();
    h.until(100).await;
    assert_eq!(h.sent(), [(10, Firing, names(&["api"]))]);
    h.up(&api).await;
    h.until(200).await;
    // The regrouped group flushes at once, since its alert is older than
    // `group_wait`, and then every minute: at 20s, 80s, 140s.
    assert_eq!(h.sent()[1..], [(140, Resolved, names(&["api"]))]);
    h.stop().await;
}

#[tokio::test(start_paused = true)]
async fn reordered_sibling_routes_keep_the_groups_log() {
    let two = "[[receiver]]\nname = \"pager\"\nwebhook = { url = \"http://hook\" }\n\
               [[receiver]]\nname = \"chat\"\nwebhook = { url = \"http://chat\" }\n";
    let timing = "group_wait = \"10s\"\ngroup_interval = \"1m\"\n";
    let core = format!("[[route]]\nmatch = {{ team = \"core\" }}\nreceiver = \"pager\"\n{timing}");
    let db = format!("[[route]]\nmatch = {{ team = \"db\" }}\nreceiver = \"chat\"\n{timing}");
    let h = Harness::start(routes(&format!("{two}{core}{db}")), Arc::default(), origin());
    h.down(&monitor("api", "core")).await;
    h.until(20).await;
    assert_eq!(h.sent(), [(10, Firing, names(&["api"]))]);
    // pager's route moves from first to second: the group it gives api is
    // the same, and is not told again.
    h.handle.set_routes(routes(&format!("{two}{db}{core}"))).await.unwrap();
    h.until(200).await;
    assert_eq!(h.sent(), [(10, Firing, names(&["api"]))]);
    h.stop().await;
}

#[tokio::test(start_paused = true)]
async fn a_log_stored_under_route_positions_still_suppresses_a_repeat() {
    let tree = route("group_wait = \"10s\"\ngroup_interval = \"1m\"\nrepeat = \"1h\"");
    let api = monitor("api", "core");
    let alert = Alert::firing(&api, origin());
    // Written by a build that keyed groups by the route's position.
    let sent = SendLog {
        receiver: "pager".into(),
        group_key: GroupKey::from_stored(r#"1:{alertname="MonitorDown",monitor="api"}"#.into()),
        at: later(origin(), Duration::from_secs(10)),
        firing: BTreeSet::from([alert.fingerprint()]),
        resolved: BTreeSet::new(),
        error: None,
    };
    let store = Arc::new(Memory {
        alerts: Mutex::new(vec![(api.id.clone(), alert)]),
        sends: Mutex::new(vec![sent]),
        ..Memory::default()
    });
    // Back half an hour later: the alert is open and was told, so nothing
    // is sent until its repeat is due, half an hour after that.
    let origin = later(origin(), Duration::from_secs(30 * 60 + 10));
    let h = Harness::start(tree, Arc::clone(&store), origin);
    h.until(29 * 60).await;
    assert_eq!(h.sent(), []);
    h.until(30 * 60 + 1).await;
    assert_eq!(h.sent(), [(30 * 60, Firing, names(&["api"]))]);
    // The repeat is logged under the key the route has now.
    let sends = store.sends.lock().unwrap();
    assert_eq!(sends.len(), 2);
    assert_eq!(sends[1].group_key.as_str(), ">pager:{alertname=\"MonitorDown\",monitor=\"api\"}");
}

/// The latest instant reachable from now in whole seconds: one second more
/// is past what the platform's `Instant` can hold.
fn latest_instant() -> Instant {
    let now = Instant::now();
    let (mut fits, mut overflows) = (0_u64, u64::MAX);
    while fits.saturating_add(1) < overflows {
        let mid = fits.midpoint(overflows);
        if now.checked_add(Duration::from_secs(mid)).is_some() {
            fits = mid;
        } else {
            overflows = mid;
        }
    }
    now.checked_add(Duration::from_secs(fits)).expect("fits")
}

const YEAR: Duration = Duration::from_hours(24 * 365);

#[test]
fn deadline_within_range_is_now_plus_ahead() {
    let now = Instant::now();
    let ahead = Duration::from_secs(90);
    assert_eq!(deadline(now, ahead), now.checked_add(ahead).expect("90 s ahead"));
}

#[test]
fn deadline_past_the_latest_instant_is_a_year_ahead() {
    // Two years short of the edge: three years ahead overflows, one does not.
    let near_edge =
        latest_instant().checked_sub(Duration::from_hours(2 * 24 * 365)).expect("two years back");
    let ahead = Duration::from_hours(3 * 24 * 365);
    assert_eq!(near_edge.checked_add(ahead), None);
    assert_eq!(deadline(near_edge, ahead), near_edge.checked_add(YEAR).expect("a year ahead"));
}

#[test]
fn deadline_with_no_year_left_is_now() {
    let edge = latest_instant();
    assert_eq!(edge.checked_add(YEAR), None);
    assert_eq!(deadline(edge, Duration::from_secs(1)), edge);
}

/// Log lines written by a [`tracing_subscriber::fmt`] subscriber.
#[derive(Clone, Debug, Default)]
struct Logs(Arc<Mutex<Vec<u8>>>);

thread_local! {
    /// Where the log lines emitted on this thread go, while a test captures them.
    static CAPTURE: std::cell::RefCell<Option<Logs>> = const { std::cell::RefCell::new(None) };
}

/// The writer of the global test subscriber: the calling thread's capture,
/// or nowhere when its test is not capturing.
struct ThreadLogs;

impl std::io::Write for ThreadLogs {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        CAPTURE.with_borrow_mut(|capture| match capture {
            Some(logs) => logs.write(buf),
            None => Ok(buf.len()),
        })
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Stops capturing this thread's log lines when dropped.
struct CaptureGuard;

impl Drop for CaptureGuard {
    fn drop(&mut self) {
        CAPTURE.set(None);
    }
}

/// Captures the log lines emitted on this thread while the guard lives.
///
/// A scoped `tracing::subscriber::set_default` is not enough: while it is the
/// only dispatcher, tracing caches each callsite's interest as computed on
/// whichever thread registers the callsite first, so another test thread
/// reaching the same log line leaves it disabled for this one. One global
/// subscriber gives every thread the same interest; its writer hands each line
/// to the emitting thread's capture.
fn capture_logs() -> (CaptureGuard, Logs) {
    static GLOBAL: std::sync::Once = std::sync::Once::new();
    GLOBAL.call_once(|| {
        let subscriber =
            tracing_subscriber::fmt().with_ansi(false).with_writer(|| ThreadLogs).finish();
        tracing::subscriber::set_global_default(subscriber)
            .expect("no other test in this crate sets a global subscriber");
    });
    // A callsite registered while the global subscriber was being set may have
    // cached a stale `never`; recompute every interest against it.
    tracing::callsite::rebuild_interest_cache();
    let logs = Logs::default();
    CAPTURE.set(Some(logs.clone()));
    (CaptureGuard, logs)
}

impl Logs {
    /// How many logged lines contain `text`.
    fn count(&self, text: &str) -> usize {
        String::from_utf8_lossy(&self.0.lock().unwrap())
            .lines()
            .filter(|l| l.contains(text))
            .count()
    }
}

impl std::io::Write for Logs {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test(start_paused = true)]
async fn a_muted_alert_is_logged_as_muted_once_not_at_every_recheck() {
    // The test's runtime is single-threaded, so the dispatcher logs here.
    let (_guard, logs) = capture_logs();
    let (windows, maintenance) = watch::channel(db_window(600));
    let h = Harness::muting(route(r#"group_wait = "10s""#), Arc::default(), origin(), maintenance);
    h.down(&monitor("db", "db")).await;
    // Five rechecks find the alert still covered by the window.
    h.until(330).await;
    assert_eq!(h.sent(), []);
    assert_eq!(logs.count("alert muted by a maintenance window"), 1);
    drop(windows);
    h.stop().await;
}
