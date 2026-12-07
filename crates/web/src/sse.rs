//! `GET /monitors/events`: the monitor list's rows, live, as server-sent
//! events.
//!
//! Each scheduler [`Event`] about a stored monitor becomes one SSE event named
//! after the monitor's row ([`monitors::dom_id`]) whose data is the row
//! rendered afresh; the htmx SSE extension swaps it into the page. A
//! [`Event::Transition`] adds nothing to the beat before it and is skipped.
//!
//! A beat's row is the same for every subscriber, and rendering it reads the
//! store twice, once for a day of minutely rollups, so it is rendered once
//! per beat and shared ([`LiveRows`], one per [`AppState`]):
//!
//! - **Key**: the beat, by its monitor and its time.
//! - **Value**: the row's SSE event, or that the monitor is no longer stored.
//! - **Bound**: the [`RECENT_BEATS`] most recent beats rendered; rendering a
//!   newer one drops the oldest. A subscriber further behind than that
//!   renders its beat itself, as before.
//! - **Dropped**: only by that bound. Nothing is reused across beats, so a
//!   monitor's next beat is read from the store afresh, and an edited or
//!   deleted monitor shows as it is now from its next event on. The list
//!   page and the lag snapshot never read it.
//!
//! Subscribers reaching one beat at once wait for a single render; a failed
//! render keeps nothing, so the next subscriber renders again. A
//! [`Event::State`] is rare and is rendered per subscriber.
//!
//! A subscriber that falls behind the broadcast has lost events, so it starts
//! over: it resubscribes (dropping the stale backlog) and sends a snapshot of
//! every stored monitor's row before carrying on with new events.
//!
//! One burst usually lags every open list at once, and the snapshot reads a
//! day of rollups for every monitor, so list subscribers lagging together
//! share one read ([`LiveRows`] again): a subscriber joins the snapshot read
//! still in flight, if any, and otherwise starts one. A finished read is
//! never served again, and a failed one is retried by the next waiter. A
//! subscriber that joins resubscribed after the read began, so a beat
//! published in that gap shows from its monitor's next event, as for any
//! beat a lagged subscriber lost.
//!
//! With `?monitor=<id>` the stream follows one monitor for its detail page
//! instead: [`detail::live`] says what each event sends, and a lagged
//! subscriber gets the page's status afresh.

use std::collections::VecDeque;
use std::convert::Infallible;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use axum::extract::{Query, State};
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use futures_util::stream;
use futures_util::{Stream, StreamExt as _};
use jiff::Timestamp;
use serde::Deserialize;
use tokio::sync::OnceCell;
use tokio::sync::broadcast::{self, error::RecvError};
use valycheck_core::{Beat, Event, Health, MonitorId};
use valycheck_store::Store;

use crate::list::{self, Status};
use crate::views::monitors::{self, Row};
use crate::{AppState, detail};

/// How many beats' rendered rows [`LiveRows`] keeps.
const RECENT_BEATS: usize = 256;

/// The monitor list's row as rendered for each of the [`RECENT_BEATS`] most
/// recent beats, and the lag snapshot in flight, shared by every list
/// subscriber; the module doc says what it keeps and when it is dropped.
#[derive(Debug, Default)]
pub(crate) struct LiveRows {
    beats: Mutex<VecDeque<(BeatKey, Slot)>>,
    /// The snapshot read in flight; dropped with its last waiter.
    snapshot: Mutex<Weak<OnceCell<Snapshot>>>,
}

/// A beat, by its monitor and its time.
type BeatKey = (MonitorId, Timestamp);

/// A beat's row once rendered: `None` when its monitor is no longer stored.
type Slot = Arc<OnceCell<Option<SseEvent>>>;

/// Every stored monitor's row, as one snapshot read them.
type Snapshot = Arc<[SseEvent]>;

impl LiveRows {
    /// `beat`'s slot, made empty and kept, dropping the oldest beyond
    /// [`RECENT_BEATS`], on first use.
    fn slot(&self, beat: &Beat) -> Slot {
        // A panic cannot leave the queue half-changed: every change is one
        // push or pop.
        let mut recent = self.beats.lock().unwrap_or_else(PoisonError::into_inner);
        let found = recent.iter().find(|((id, at), _)| *at == beat.at && *id == beat.monitor);
        if let Some((_, slot)) = found {
            return Arc::clone(slot);
        }
        let slot = Slot::default();
        if recent.len() >= RECENT_BEATS {
            recent.pop_front();
        }
        recent.push_back(((beat.monitor.clone(), beat.at), Arc::clone(&slot)));
        slot
    }

    /// `beat`'s row: the one kept for it, else the result of `render`, kept
    /// once it succeeds. Concurrent calls for one beat run `render` once.
    async fn get_or_render<F>(
        &self,
        beat: &Beat,
        render: impl FnOnce() -> F,
    ) -> valycheck_store::Result<Option<SseEvent>>
    where
        F: Future<Output = valycheck_store::Result<Option<SseEvent>>>,
    {
        self.slot(beat).get_or_try_init(render).await.cloned()
    }

    /// The snapshot read in flight, else the result of `read`. Concurrent
    /// calls share one `read`; a call after it finished reads afresh.
    async fn snapshot<F>(&self, read: impl FnOnce() -> F) -> valycheck_store::Result<Snapshot>
    where
        F: Future<Output = valycheck_store::Result<Snapshot>>,
    {
        let in_flight = {
            // A panic cannot leave the handle half-changed: it is one store.
            let mut current = self.snapshot.lock().unwrap_or_else(PoisonError::into_inner);
            match current.upgrade() {
                Some(cell) if !cell.initialized() => cell,
                _ => {
                    let cell = Arc::default();
                    *current = Arc::downgrade(&cell);
                    cell
                }
            }
        };
        in_flight.get_or_try_init(read).await.cloned()
    }
}

/// The stream's query: which monitor's detail page it is for, if any.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct EventsQuery {
    monitor: Option<String>,
}

/// What a stream renders.
enum View {
    /// The monitor list's rows.
    List,
    /// One monitor's detail page.
    Detail(MonitorId),
}

/// `GET /monitors/events[?monitor=<id>]`: the row stream, or one monitor's
/// detail stream, kept open with SSE comments.
pub(crate) async fn events(
    State(state): State<AppState>,
    Query(query): Query<EventsQuery>,
) -> Sse<impl Stream<Item = Result<SseEvent, Infallible>>> {
    let view = query.monitor.map_or(View::List, |id| View::Detail(MonitorId::new(id)));
    let feed = Feed {
        store: state.store,
        events: state.events.subscribe(),
        live_rows: state.live_rows,
        view,
        pending: VecDeque::new(),
    };
    let feed = stream::unfold(feed, Feed::next).take_until(state.shutdown.cancelled_owned());
    Sse::new(feed).keep_alive(KeepAlive::default())
}

/// One subscriber's position in the event broadcast.
struct Feed {
    store: Store,
    events: broadcast::Receiver<Event>,
    /// The rows rendered for recent beats, shared with every other feed.
    live_rows: Arc<LiveRows>,
    view: View,
    /// Events still to send.
    pending: VecDeque<SseEvent>,
}

impl Feed {
    /// The next row to send, or `None` once the broadcast has closed.
    async fn next(mut self) -> Option<(Result<SseEvent, Infallible>, Self)> {
        loop {
            if let Some(row) = self.pending.pop_front() {
                return Some((Ok(row), self));
            }
            match self.events.recv().await {
                Ok(event) => self.pending = self.render(&event).await,
                Err(RecvError::Lagged(missed)) => {
                    tracing::debug!(missed, "SSE subscriber lagged; sending a snapshot");
                    self.events = self.events.resubscribe();
                    self.pending = self.snapshot().await;
                }
                Err(RecvError::Closed) => return None,
            }
        }
    }

    /// What `event` sends to this subscriber.
    async fn render(&self, event: &Event) -> VecDeque<SseEvent> {
        match &self.view {
            View::List => self.row(event).await.into_iter().collect(),
            View::Detail(id) => detail::live(&self.store, id, event).await.into(),
        }
    }

    /// The row `event` changes, unless the event changes nothing shown or
    /// its monitor is no longer stored. A beat's row is rendered once for
    /// every feed ([`LiveRows`]).
    async fn row(&self, event: &Event) -> Option<SseEvent> {
        let id = event.monitor();
        let result = match event {
            Event::Beat(beat) => {
                let status = Status { health: Some(beat.health), latency: beat.outcome.latency };
                let render = || self.render_row(id, status);
                self.live_rows.get_or_render(beat, render).await
            }
            Event::State { health, .. } => self.state_row(id, *health).await,
            Event::Transition { .. } => return None,
        };
        match result {
            Ok(row) => row,
            Err(e) => {
                tracing::warn!(monitor = %id, error = %e, "cannot render a live row");
                None
            }
        }
    }

    /// `id`'s row with `health` and its stored latency.
    async fn state_row(
        &self,
        id: &MonitorId,
        health: Health,
    ) -> valycheck_store::Result<Option<SseEvent>> {
        let status = Status { health: Some(health), ..Status::stored(&self.store, id).await? };
        self.render_row(id, status).await
    }

    /// `id`'s row with `status`, read from the store now, unless the
    /// monitor is no longer stored.
    async fn render_row(
        &self,
        id: &MonitorId,
        status: Status,
    ) -> valycheck_store::Result<Option<SseEvent>> {
        let Some(monitor) = self.store.monitor(id).await? else {
            return Ok(None);
        };
        let row = list::row(&self.store, &monitor, status, Timestamp::now()).await?;
        Ok(Some(to_event(&row)))
    }

    /// Every stored monitor's row, or the detail page's status.
    async fn snapshot(&self) -> VecDeque<SseEvent> {
        if let View::Detail(id) = &self.view {
            return detail::live_snapshot(&self.store, id).await.into();
        }
        let read = || async {
            let rows = list::rows(&self.store, Timestamp::now()).await?;
            Ok(rows.iter().map(to_event).collect())
        };
        match self.live_rows.snapshot(read).await {
            Ok(rows) => rows.iter().cloned().collect(),
            Err(e) => {
                tracing::warn!(error = %e, "cannot render the snapshot of live rows");
                VecDeque::new()
            }
        }
    }
}

fn to_event(row: &Row) -> SseEvent {
    SseEvent::default().event(monitors::dom_id(&row.id)).data(monitors::row(row).into_string())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use axum::Router;
    use axum::body::{Body, BodyDataStream};
    use axum::http::{Request, StatusCode, header};
    use futures_util::StreamExt;
    use tempfile::TempDir;
    use tower::ServiceExt;
    use valycheck_core::{Beat, Health, Monitor, Outcome, Verdict};

    use super::*;
    use crate::test_support::{monitor, state};

    /// An upper bound for waiting on the stream, never a delay.
    const PATIENCE: Duration = Duration::from_secs(10);

    struct App {
        router: Router,
        store: Store,
        events: broadcast::Sender<Event>,
        _dir: TempDir,
    }

    impl App {
        async fn new(capacity: usize, monitors: &[&Monitor]) -> Self {
            let (state, dir) = state().await;
            let (events, _) = broadcast::channel(capacity);
            let state = state.with_events(events.clone());
            for monitor in monitors {
                state.store.insert_monitor(monitor).await.unwrap();
            }
            let store = state.store.clone();
            Self { router: list::routes().with_state(state), store, events, _dir: dir }
        }

        /// Opens the stream; the subscription exists once this returns.
        async fn subscribe(&self) -> Rows {
            self.subscribe_to("/monitors/events").await
        }

        async fn subscribe_to(&self, uri: &str) -> Rows {
            let request = Request::get(uri).body(Body::empty()).unwrap();
            let response = self.router.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(response.headers()[header::CONTENT_TYPE], "text/event-stream");
            Rows { body: response.into_body().into_data_stream(), seen: String::new() }
        }

        fn publish(&self, monitor: &Monitor, verdict: Verdict, health: Health, latency_ms: u64) {
            self.events.send(Event::Beat(beat(monitor, verdict, health, latency_ms))).unwrap();
        }
    }

    /// A beat of `monitor` now.
    fn beat(monitor: &Monitor, verdict: Verdict, health: Health, latency_ms: u64) -> Beat {
        let outcome = Outcome {
            verdict,
            latency: Some(Duration::from_millis(latency_ms)),
            cert_expires_at: None,
        };
        Beat { monitor: monitor.id.clone(), at: Timestamp::now(), outcome, health }
    }

    /// What the stream has sent so far.
    struct Rows {
        body: BodyDataStream,
        seen: String,
    }

    impl Rows {
        /// Reads until everything read so far holds every one of `needles`.
        async fn until(&mut self, needles: &[&str]) -> &str {
            let read = async {
                while !needles.iter().all(|n| self.seen.contains(n)) {
                    let chunk = self.body.next().await.expect("stream ended").unwrap();
                    self.seen.push_str(std::str::from_utf8(&chunk).unwrap());
                }
            };
            let done = tokio::time::timeout(PATIENCE, read).await.is_ok();
            assert!(done, "no {needles:?} in {}", self.seen);
            &self.seen
        }

        fn clear(&mut self) {
            self.seen.clear();
        }
    }

    fn event_line(monitor: &Monitor) -> String {
        format!("event: {}\n", monitors::dom_id(&monitor.id))
    }

    #[tokio::test]
    async fn a_published_beat_arrives_as_its_row() {
        let api = monitor("api");
        let app = App::new(16, &[&api]).await;
        let mut stream = app.subscribe().await;

        // A transition adds nothing to the beat, so it sends nothing.
        let transition =
            valycheck_core::Transition { from: Health::Up, to: Health::Down, at: Timestamp::now() };
        app.events.send(Event::Transition { monitor: api.id.clone(), transition }).unwrap();
        let down = Verdict::Down { reason: "refused".to_owned() };
        app.publish(&api, down, Health::Down, 42);

        let seen = stream.until(&[&event_line(&api), "badge-down", "42 ms"]).await;
        assert_eq!(seen.matches("event: ").count(), 1, "{seen}");
        let tr = format!(r#"data: <tr id="{}""#, monitors::dom_id(&api.id));
        assert!(seen.contains(&tr), "{seen}");
    }

    #[tokio::test]
    async fn a_detail_stream_sends_only_its_monitors_status_and_beats() {
        let (api, db) = (monitor("my api"), monitor("db"));
        let app = App::new(16, &[&api, &db]).await;
        let mut stream = app.subscribe_to("/monitors/events?monitor=my%20api").await;

        app.publish(&db, Verdict::Up, Health::Up, 7);
        let down = Verdict::Down { reason: "refused".to_owned() };
        app.publish(&api, down, Health::Down, 42);

        let seen = stream.until(&["event: status\n", "event: beat\n", "refused"]).await;
        assert_eq!(seen.matches("event: ").count(), 2, "{seen}");
        assert!(seen.contains("badge-down") && seen.contains("42 ms"), "{seen}");
        assert!(!seen.contains("7 ms"), "another monitor's beat: {seen}");
        assert!(seen.contains("data: <tr><td class=\"time\">"), "{seen}");
    }

    #[tokio::test]
    async fn a_lagged_subscriber_gets_a_snapshot_then_new_events() {
        let (api, db) = (monitor("api"), monitor("db"));
        let app = App::new(2, &[&api, &db]).await;
        let mut stream = app.subscribe().await;

        // More beats than the channel holds, before the stream reads one.
        for ms in 1..=5 {
            app.publish(&api, Verdict::Up, Health::Up, ms);
        }
        // The snapshot has every stored monitor, `db` too, as stored: no
        // beat reached the store, so neither has data.
        let seen = stream.until(&[&event_line(&api), &event_line(&db)]).await;
        assert_eq!(seen.matches("badge-none").count(), 2, "{seen}");
        assert!(!seen.contains(" ms<"), "the lost beats are not replayed: {seen}");

        stream.clear();
        app.publish(&db, Verdict::Up, Health::Up, 7);
        let seen = stream.until(&[&event_line(&db), "badge-up", "7 ms"]).await;
        assert!(!seen.contains(&event_line(&api)), "{seen}");
    }

    /// Renders `beat` through `rows` as `n` concurrent subscribers would,
    /// counting the renders in `renders`.
    async fn render_concurrently(
        rows: &LiveRows,
        beat: &Beat,
        n: usize,
        renders: &std::sync::atomic::AtomicUsize,
    ) -> Vec<Option<SseEvent>> {
        let one = || async {
            let render = || async {
                renders.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                // Let the other subscribers reach the beat while it renders.
                tokio::task::yield_now().await;
                Ok(Some(SseEvent::default().data("row")))
            };
            rows.get_or_render(beat, render).await.unwrap()
        };
        futures_util::future::join_all((0..n).map(|_| one())).await
    }

    #[tokio::test]
    async fn subscribers_to_one_beat_render_its_row_once() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let rows = LiveRows::default();
        let api = monitor("api");
        let first = beat(&api, Verdict::Up, Health::Up, 1);
        let renders = AtomicUsize::new(0);

        let sent = render_concurrently(&rows, &first, 8, &renders).await;
        assert_eq!(sent.len(), 8);
        assert!(sent.iter().all(Option::is_some));
        assert_eq!(renders.load(Ordering::SeqCst), 1, "one render, so one rollup read");

        // The monitor's next beat is not served the first one's row.
        let mut next = beat(&api, Verdict::Up, Health::Up, 2);
        next.at = first.at.checked_add(jiff::SignedDuration::from_secs(30)).unwrap();
        render_concurrently(&rows, &next, 8, &renders).await;
        assert_eq!(renders.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_failed_render_keeps_nothing_and_old_beats_are_dropped() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let rows = LiveRows::default();
        let api = monitor("api");
        let first = beat(&api, Verdict::Up, Health::Up, 1);
        let failed =
            rows.get_or_render(&first, || async { Err(valycheck_store::Error::NoScopes) }).await;
        assert!(failed.is_err());
        let renders = AtomicUsize::new(0);
        render_concurrently(&rows, &first, 2, &renders).await;
        assert_eq!(renders.load(Ordering::SeqCst), 1, "the failure was not kept");

        // As many newer beats as are kept push the first one out.
        for secs in 1..=i64::try_from(RECENT_BEATS).unwrap() {
            let mut newer = first.clone();
            newer.at = first.at.checked_add(jiff::SignedDuration::from_secs(secs)).unwrap();
            render_concurrently(&rows, &newer, 1, &renders).await;
        }
        assert_eq!(rows.beats.lock().unwrap().len(), RECENT_BEATS);
        let before = renders.load(Ordering::SeqCst);
        render_concurrently(&rows, &first, 1, &renders).await;
        assert_eq!(renders.load(Ordering::SeqCst), before + 1, "rendered afresh");
    }

    #[tokio::test]
    async fn subscribers_lagging_together_share_one_snapshot_read() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let rows = LiveRows::default();
        let reads = AtomicUsize::new(0);
        let one = || async {
            let read = || async {
                reads.fetch_add(1, Ordering::SeqCst);
                // Let the other subscribers reach the snapshot while it reads.
                tokio::task::yield_now().await;
                Ok(Snapshot::from([SseEvent::default().data("row")]))
            };
            rows.snapshot(read).await.unwrap()
        };
        let sent = futures_util::future::join_all((0..8).map(|_| one())).await;
        assert!(sent.iter().all(|rows| rows.len() == 1));
        assert_eq!(reads.load(Ordering::SeqCst), 1, "one read for the burst");

        // A failed read keeps nothing, and a finished one is not served again.
        let failed = rows.snapshot(|| async { Err(valycheck_store::Error::NoScopes) }).await;
        assert!(failed.is_err());
        one().await;
        one().await;
        assert_eq!(reads.load(Ordering::SeqCst), 3, "each later lag reads afresh");
    }

    #[tokio::test]
    async fn every_list_subscriber_gets_a_beat_and_an_edit_shows_at_the_next_one() {
        let api = monitor("api");
        let app = App::new(16, &[&api]).await;
        let mut first = app.subscribe().await;
        let mut second = app.subscribe().await;

        app.publish(&api, Verdict::Up, Health::Up, 42);
        for stream in [&mut first, &mut second] {
            let seen = stream.until(&[&event_line(&api), "badge-up", "42 ms"]).await;
            assert!(seen.contains(r#"<a href="/monitors/api">api</a>"#), "{seen}");
            stream.clear();
        }

        // Renamed: the next beat is rendered from the store, not from the
        // row kept for the last one.
        let mut renamed = api.clone().into_parts();
        renamed.name = "public api".to_owned();
        assert!(app.store.update_monitor(&Monitor::new(renamed).unwrap()).await.unwrap());
        app.publish(&api, Verdict::Up, Health::Up, 43);
        for stream in [&mut first, &mut second] {
            let seen = stream.until(&["43 ms"]).await;
            assert!(seen.contains(r#"<a href="/monitors/api">public api</a>"#), "{seen}");
        }
    }
}
