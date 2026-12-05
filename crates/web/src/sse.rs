//! `GET /monitors/events`: the monitor list's rows, live, as server-sent
//! events.
//!
//! Each scheduler [`Event`] about a stored monitor becomes one SSE event named
//! after the monitor's row ([`monitors::dom_id`]) whose data is the row
//! rendered afresh; the htmx SSE extension swaps it into the page. A
//! [`Event::Transition`] adds nothing to the beat before it and is skipped.
//!
//! A subscriber that falls behind the broadcast has lost events, so it starts
//! over: it resubscribes (dropping the stale backlog) and sends a snapshot of
//! every stored monitor's row before carrying on with new events.
//!
//! With `?monitor=<id>` the stream follows one monitor for its detail page
//! instead: [`detail::live`] says what each event sends, and a lagged
//! subscriber gets the page's status afresh.

use std::collections::VecDeque;
use std::convert::Infallible;

use axum::extract::{Query, State};
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use futures_util::stream;
use futures_util::{Stream, StreamExt as _};
use jiff::Timestamp;
use serde::Deserialize;
use tokio::sync::broadcast::{self, error::RecvError};
use valycheck_core::{Event, MonitorId};
use valycheck_store::Store;

use crate::list::{self, Status};
use crate::views::monitors::{self, Row};
use crate::{AppState, detail};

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
    /// its monitor is no longer stored.
    async fn row(&self, event: &Event) -> Option<SseEvent> {
        let id = event.monitor();
        let result = async {
            let status = match event {
                Event::Beat(beat) => {
                    Status { health: Some(beat.health), latency: beat.outcome.latency }
                }
                Event::State { health, .. } => {
                    Status { health: Some(*health), ..Status::stored(&self.store, id).await? }
                }
                Event::Transition { .. } => return Ok(None),
            };
            let Some(monitor) = self.store.monitor(id).await? else {
                return Ok(None);
            };
            list::row(&self.store, &monitor, status, Timestamp::now()).await.map(Some)
        };
        match result.await {
            Ok(row) => row.as_ref().map(to_event),
            Err(e) => {
                tracing::warn!(monitor = %id, error = %e, "cannot render a live row");
                None
            }
        }
    }

    /// Every stored monitor's row, or the detail page's status.
    async fn snapshot(&self) -> VecDeque<SseEvent> {
        if let View::Detail(id) = &self.view {
            return detail::live_snapshot(&self.store, id).await.into();
        }
        match list::rows(&self.store, Timestamp::now()).await {
            Ok(rows) => rows.iter().map(to_event).collect(),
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
            Self { router: list::routes().with_state(state), events, _dir: dir }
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
            let outcome = Outcome {
                verdict,
                latency: Some(Duration::from_millis(latency_ms)),
                cert_expires_at: None,
            };
            let beat = Beat { monitor: monitor.id.clone(), at: Timestamp::now(), outcome, health };
            self.events.send(Event::Beat(beat)).unwrap();
        }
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
}
