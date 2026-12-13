//! The alerting pages: `GET /alerts`, live over `GET /alerts/events`, and
//! `GET /receivers` with a "send test" button. The receivers are whatever
//! [`AppState`] holds, so a config reload replaces them.
//!
//! The web cannot name the dispatcher, so it is reached through an
//! [`AlertChanged`] broadcast and a [`TestSender`] the binary implements.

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
const RESOLVED_SHOWN: u32 = 20;
const HISTORY_SHOWN: u32 = 100;
const SENDS_SHOWN: u32 = 10;

/// Some stored alert changed; sent after the change is stored, as the page
/// re-reads the store on each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlertChanged {
    /// The monitor whose alert changed.
    pub monitor: MonitorId,
}

/// Boxed, so [`TestSender`] can be used as `dyn TestSender`.
pub type TestFuture<'a> = Pin<Box<dyn Future<Output = Result<(), ControlError>> + Send + 'a>>;

/// Sends a test notification to one receiver, for the receivers page.
pub trait TestSender: fmt::Debug + Send + Sync + 'static {
    /// Sends a test notification to `receiver`.
    ///
    /// # Errors
    ///
    /// Why it was not sent; the page and the send history show it.
    fn send_test<'a>(&'a self, receiver: &'a str) -> TestFuture<'a>;
}

/// A receiver as the receivers page shows it: no secrets, so a URL is cut
/// to its scheme and host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReceiverInfo {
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
            Receiver::Webhook(hook) => ("webhook", hook.url.origin()),
            Receiver::Alertmanager(am) => ("alertmanager", am.url.origin()),
        };
        Self { name: name.to_owned(), kind, target }
    }

    pub(crate) fn all(receivers: &BTreeMap<String, Receiver>) -> Vec<Self> {
        receivers.iter().map(|(name, receiver)| Self::new(name, receiver)).collect()
    }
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

async fn read_alerts(store: &Store) -> valycheck_store::Result<Alerts> {
    Ok(Alerts {
        firing: store.open_alerts().await?,
        resolved: store.resolved_alerts(RESOLVED_SHOWN).await?,
        history: store.alert_history(HISTORY_SHOWN).await?,
    })
}

async fn alerts(State(state): State<AppState>) -> Answer {
    let alerts = read_alerts(&state.store)
        .await
        .map_err(|e| views::internal("cannot render the alerts page", e))?;
    Ok(view::page(&alerts, Timestamp::now()))
}

/// `GET /alerts/events`: the page's sections afresh after each change.
async fn events(
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = Result<SseEvent, Infallible>>> {
    let feed =
        Feed { store: state.store, changes: state.alerts.subscribe(), pending: VecDeque::new() };
    let feed = stream::unfold(feed, Feed::next).take_until(state.shutdown.cancelled_owned());
    Sse::new(feed).keep_alive(KeepAlive::default())
}

struct Feed {
    store: Store,
    changes: broadcast::Receiver<AlertChanged>,
    pending: VecDeque<SseEvent>,
}

impl Feed {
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

async fn card(
    store: &Store,
    receiver: &ReceiverInfo,
    result: Option<TestResult>,
) -> valycheck_store::Result<Markup> {
    let sends: Vec<SendRecord> = store.sends_to(&receiver.name, SENDS_SHOWN).await?;
    Ok(view::receiver_card(&ReceiverCard { receiver, sends: &sends, result }))
}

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

#[derive(Debug, Deserialize)]
struct TestForm {
    receiver: String,
}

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
