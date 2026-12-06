//! The alerting pages: `GET /alerts` (firing, resolved and the history,
//! live over `GET /alerts/events`) and `GET /receivers` (the receivers
//! from `valycheck.toml`, read-only, with their send history and a "send
//! test" button posting to `POST /receivers/test`). The receivers are
//! whatever [`AppState`] holds, and a config reload replaces them after the
//! server has started: a receiver left out loses its card and no test is
//! sent to it, and one whose target changed is shown with the new one.
//!
//! The web cannot name the dispatcher, so two handles in [`AppState`]
//! reach it: an [`AlertChanged`] broadcast, sent after each change to the
//! stored alerts, and a [`TestSender`], which the binary implements over
//! its receivers.

use std::collections::BTreeMap;
use std::collections::VecDeque;
use std::convert::Infallible;
use std::fmt;
use std::pin::Pin;

use axum::Router;
use axum::extract::{Form, State};
use axum::http::StatusCode;
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::routing::{get, post};
use futures_util::{Stream, StreamExt as _, stream};
use jiff::Timestamp;
use maud::Markup;
use serde::Deserialize;
use tokio::sync::broadcast::{self, error::RecvError, error::TryRecvError};
use valycheck_core::MonitorId;
use valycheck_notify::{Receiver, TEST_GROUP_KEY};
use valycheck_store::{SendRecord, Store};

use crate::views::alerts::{self as view, Alerts, ReceiverCard, TestResult};
use crate::{AppState, ControlError, views};

/// Where the alerts page streams from.
pub(crate) const EVENTS_URL: &str = "/alerts/events";
/// How many resolved alerts the page shows.
const RESOLVED_SHOWN: u32 = 20;
/// How many alert episodes the history shows.
const HISTORY_SHOWN: u32 = 100;
/// How many sends each receiver's history shows.
const SENDS_SHOWN: u32 = 10;

/// Some stored alert changed: one fired or one resolved. The alerts page
/// re-reads the store on each, so the change is stored before it is sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlertChanged {
    /// The monitor whose alert changed.
    pub monitor: MonitorId,
}

/// What [`TestSender::send_test`] returns: boxed, so the trait can be used
/// as `dyn TestSender`.
pub type TestFuture<'a> = Pin<Box<dyn Future<Output = Result<(), ControlError>> + Send + 'a>>;

/// Sends a test notification to one receiver, as the receivers page's
/// "send test" button asks. The binary implements it over the same
/// notifiers the dispatcher uses.
pub trait TestSender: fmt::Debug + Send + Sync + 'static {
    /// Sends a test notification to the receiver called `receiver`.
    ///
    /// # Errors
    ///
    /// Why it was not sent; the page shows its `Display` and the
    /// receiver's send history keeps it.
    fn send_test<'a>(&'a self, receiver: &'a str) -> TestFuture<'a>;
}

/// A receiver as the receivers page shows it: no secrets, so a URL is cut
/// to its scheme and host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReceiverInfo {
    /// The name routes refer to.
    pub name: String,
    /// `email`, `webhook` or `alertmanager`.
    pub kind: &'static str,
    /// Where it sends: the recipients, or the URL's origin.
    pub target: String,
}

impl ReceiverInfo {
    pub(crate) fn new(name: &str, receiver: &Receiver) -> Self {
        let (kind, target) = match receiver {
            Receiver::Email(email) => {
                let to: Vec<String> = email.to().iter().map(ToString::to_string).collect();
                ("email", to.join(", "))
            }
            Receiver::Webhook(hook) => ("webhook", origin(hook.url.as_str())),
            Receiver::Alertmanager(am) => ("alertmanager", origin(am.url.as_str())),
        };
        Self { name: name.to_owned(), kind, target }
    }

    /// Every receiver, by name.
    pub(crate) fn all(receivers: &BTreeMap<String, Receiver>) -> Vec<Self> {
        receivers.iter().map(|(name, receiver)| Self::new(name, receiver)).collect()
    }
}

/// `url`'s scheme and host (with port), without credentials, path or
/// query, which may hold tokens.
fn origin(url: &str) -> String {
    let (scheme, rest) = url.split_once("://").unwrap_or(("", url));
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    format!("{scheme}://{host}")
}

/// The alerts and receivers pages.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/alerts", get(alerts))
        .route(EVENTS_URL, get(events))
        .route("/receivers", get(receivers))
        .route("/receivers/test", post(send_test))
}

type Answer = Result<Markup, (StatusCode, Markup)>;

/// Firing, recently resolved and the history, as stored.
async fn read_alerts(store: &Store) -> valycheck_store::Result<Alerts> {
    Ok(Alerts {
        firing: store.open_alerts().await?,
        resolved: store.resolved_alerts(RESOLVED_SHOWN).await?,
        history: store.alert_history(HISTORY_SHOWN).await?,
    })
}

/// `GET /alerts`: firing, resolved and the history.
async fn alerts(State(state): State<AppState>) -> Answer {
    let alerts = read_alerts(&state.store)
        .await
        .map_err(|e| views::internal("cannot render the alerts page", e))?;
    Ok(view::page(&alerts, Timestamp::now()))
}

/// `GET /alerts/events`: the alerts page's three sections afresh after
/// each change, kept open with SSE comments.
async fn events(
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = Result<SseEvent, Infallible>>> {
    let feed =
        Feed { store: state.store, changes: state.alerts.subscribe(), pending: VecDeque::new() };
    let feed = stream::unfold(feed, Feed::next).take_until(state.shutdown.cancelled_owned());
    Sse::new(feed).keep_alive(KeepAlive::default())
}

/// One subscriber's position in the alert broadcast.
struct Feed {
    store: Store,
    changes: broadcast::Receiver<AlertChanged>,
    /// Events still to send.
    pending: VecDeque<SseEvent>,
}

impl Feed {
    /// The next event to send, or `None` once the broadcast has closed.
    async fn next(mut self) -> Option<(Result<SseEvent, Infallible>, Self)> {
        loop {
            if let Some(event) = self.pending.pop_front() {
                return Some((Ok(event), self));
            }
            match self.changes.recv().await {
                Ok(_) => {}
                // Every change re-reads the store, so missed ones are only
                // missed renders.
                Err(RecvError::Lagged(_)) => self.changes = self.changes.resubscribe(),
                Err(RecvError::Closed) => return None,
            }
            // One render covers every change already queued.
            while let Ok(_) | Err(TryRecvError::Lagged(_)) = self.changes.try_recv() {}
            self.pending = self.render().await;
        }
    }

    async fn render(&self) -> VecDeque<SseEvent> {
        match read_alerts(&self.store).await {
            Ok(alerts) => view::sections(&alerts, Timestamp::now())
                .into_iter()
                .map(|(name, markup)| SseEvent::default().event(name).data(markup.into_string()))
                .collect(),
            Err(e) => {
                tracing::warn!(error = %e, "cannot render live alerts");
                VecDeque::new()
            }
        }
    }
}

/// `receiver`'s card: its configuration and its latest sends.
async fn card(
    store: &Store,
    receiver: &ReceiverInfo,
    result: Option<TestResult>,
) -> valycheck_store::Result<Markup> {
    let sends: Vec<SendRecord> = store.sends_to(&receiver.name, SENDS_SHOWN).await?;
    Ok(view::receiver_card(&ReceiverCard { receiver, sends: &sends, result }))
}

/// `GET /receivers`: every receiver, with its send history.
async fn receivers(State(state): State<AppState>) -> Answer {
    let receivers = state.receivers.get();
    let mut cards = Vec::with_capacity(receivers.len());
    for receiver in receivers.iter() {
        let result = card(&state.store, receiver, None)
            .await
            .map_err(|e| views::internal("cannot render the receivers page", e));
        cards.push(result?);
    }
    Ok(view::receivers_page(&cards))
}

/// The test send form: which receiver.
#[derive(Debug, Deserialize)]
struct TestForm {
    receiver: String,
}

/// `POST /receivers/test`: sends a test notification to one receiver,
/// logs it in the receiver's send history and answers with its card
/// afresh, the outcome on top.
async fn send_test(State(state): State<AppState>, Form(form): Form<TestForm>) -> Answer {
    let receivers = state.receivers.get();
    let Some(receiver) = receivers.iter().find(|r| r.name == form.receiver) else {
        return Err(views::error_page(StatusCode::NOT_FOUND, "There is no such receiver."));
    };
    let result = match &state.test_sender {
        None => TestResult::Unavailable,
        Some(sender) => {
            let outcome = sender.send_test(&receiver.name).await.map_err(|e| e.to_string());
            let record = SendRecord {
                receiver: receiver.name.clone(),
                group_key: TEST_GROUP_KEY.to_owned(),
                at: Timestamp::now(),
                firing: Vec::new(),
                resolved: Vec::new(),
                error: outcome.as_ref().err().cloned(),
            };
            if let Err(e) = state.store.record_send(&record).await {
                return Err(views::internal("cannot record a test send", e));
            }
            match outcome {
                Ok(()) => TestResult::Sent,
                Err(error) => {
                    tracing::warn!(receiver = %receiver.name, error = %error, "test send failed");
                    TestResult::Failed(error)
                }
            }
        }
    };
    card(&state.store, receiver, Some(result))
        .await
        .map_err(|e| views::internal("cannot render a receiver's card", e))
}

#[cfg(test)]
mod tests;
