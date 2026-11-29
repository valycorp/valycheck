//! The push endpoint: `GET` or `POST /push/{token}`, the heartbeat of a push
//! monitor.
//!
//! A call reports the monitor up, or down with `?status=down`; `msg` is the
//! reason a down report carries and `ping` a latency in milliseconds. The
//! route is public and exempt from the CSRF check (see the auth module): the
//! token is the only credential. Handing the report to the monitor is the
//! [`PushSink`]'s job, which the scheduler implements.

use std::fmt;
use std::time::Duration;

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::get;
use serde::Deserialize;
use valycheck_core::{Outcome, Verdict};

use crate::AppState;

/// The longest `msg` kept, in characters; the rest is dropped.
const MAX_MESSAGE: usize = 256;

/// Where push reports go: the running push monitors.
pub trait PushSink: fmt::Debug + Send + Sync + 'static {
    /// Hands `outcome` to the monitor whose push token is `token`.
    ///
    /// Implementations compare `token` with every monitor's token in
    /// constant time (see [`valycheck_core::PushCheck::accepts`]), so an
    /// unknown token costs the same as a known one.
    ///
    /// # Errors
    ///
    /// [`UnknownToken`] when no running monitor has `token`.
    fn push(&self, token: &str, outcome: Outcome) -> Result<(), UnknownToken>;
}

/// No running monitor has the token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnknownToken;

impl fmt::Display for UnknownToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("unknown push token")
    }
}

impl std::error::Error for UnknownToken {}

/// The sink before a scheduler is attached: every token is unknown.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct NoPushes;

impl PushSink for NoPushes {
    fn push(&self, _token: &str, _outcome: Outcome) -> Result<(), UnknownToken> {
        Err(UnknownToken)
    }
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/push/{token}", get(push).post(push))
}

/// The reported status, `up` when left out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    #[default]
    Up,
    Down,
}

/// The query of a push call. Anything else in it is ignored.
#[derive(Debug, Default, Deserialize)]
struct Report {
    #[serde(default)]
    status: Status,
    msg: Option<String>,
    /// Milliseconds.
    ping: Option<f64>,
}

impl Report {
    /// The outcome reported, or `None` when `ping` is not a non-negative
    /// number of milliseconds.
    fn outcome(self) -> Option<Outcome> {
        let latency = match self.ping {
            Some(ms) => Some(Duration::try_from_secs_f64(ms).ok()?.checked_div(1000)?),
            None => None,
        };
        let verdict = match self.status {
            Status::Up => Verdict::Up,
            Status::Down => {
                let reason = self.msg.filter(|m| !m.trim().is_empty());
                let reason = reason.map_or_else(
                    || "pushed down".to_owned(),
                    |m| m.chars().take(MAX_MESSAGE).collect(),
                );
                Verdict::Down { reason }
            }
        };
        Some(Outcome { verdict, latency, cert_expires_at: None })
    }
}

/// Hands the report to the token's monitor: `200`, `404` for an unknown
/// token, `400` for a malformed query.
async fn push(
    State(state): State<AppState>,
    Path(token): Path<String>,
    Query(report): Query<Report>,
) -> (StatusCode, &'static str) {
    let Some(outcome) = report.outcome() else {
        return (StatusCode::BAD_REQUEST, "ping must be a non-negative number of milliseconds");
    };
    match state.push.push(&token, outcome) {
        Ok(()) => (StatusCode::OK, "ok"),
        Err(UnknownToken) => (StatusCode::NOT_FOUND, "unknown push token"),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    use super::*;
    use crate::router;
    use crate::test_support::state;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef";

    /// A sink that knows [`TOKEN`] and keeps what was pushed to it.
    #[derive(Debug, Default)]
    struct Recorder(Mutex<Vec<Outcome>>);

    impl PushSink for Recorder {
        fn push(&self, token: &str, outcome: Outcome) -> Result<(), UnknownToken> {
            if token != TOKEN {
                return Err(UnknownToken);
            }
            self.0.lock().unwrap().push(outcome);
            Ok(())
        }
    }

    async fn call(sink: Arc<Recorder>, request: Request<Body>) -> (StatusCode, String) {
        let (state, _dir) = state().await;
        let response = router(state.with_push(sink)).oneshot(request).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 1024).await.unwrap();
        (status, String::from_utf8(body.to_vec()).unwrap())
    }

    async fn get(sink: Arc<Recorder>, uri: &str) -> (StatusCode, String) {
        call(sink, Request::get(uri).body(Body::empty()).unwrap()).await
    }

    #[tokio::test]
    async fn a_bare_push_reports_up() {
        let sink = Arc::default();
        let (status, body) = get(Arc::clone(&sink), &format!("/push/{TOKEN}")).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "ok"));
        let up = Outcome { verdict: Verdict::Up, latency: None, cert_expires_at: None };
        assert_eq!(*sink.0.lock().unwrap(), [up]);
    }

    #[tokio::test]
    async fn a_post_from_a_script_reports_down_with_its_message_and_ping() {
        let sink = Arc::default();
        // No Origin, no HX-Request: push is exempt from the CSRF check.
        let uri = format!("/push/{TOKEN}?status=down&msg=disk%20full&ping=12.5");
        let request = Request::post(uri).body(Body::empty()).unwrap();
        assert_eq!(call(Arc::clone(&sink), request).await.0, StatusCode::OK);
        let down = Outcome {
            verdict: Verdict::Down { reason: "disk full".to_owned() },
            latency: Some(Duration::from_micros(12_500)),
            cert_expires_at: None,
        };
        assert_eq!(*sink.0.lock().unwrap(), [down]);
    }

    #[tokio::test]
    async fn a_down_push_without_a_message_says_so() {
        let sink = Arc::default();
        get(Arc::clone(&sink), &format!("/push/{TOKEN}?status=down")).await;
        let reason = |o: &Outcome| match &o.verdict {
            Verdict::Down { reason } => reason.clone(),
            Verdict::Up => String::new(),
        };
        assert_eq!(sink.0.lock().unwrap().iter().map(reason).collect::<Vec<_>>(), ["pushed down"]);
    }

    #[tokio::test]
    async fn an_unknown_token_is_not_found() {
        let sink = Arc::default();
        let (status, body) = get(Arc::clone(&sink), "/push/0123456789abcdef0123456789abcdee").await;
        assert_eq!((status, body.as_str()), (StatusCode::NOT_FOUND, "unknown push token"));
        assert!(sink.0.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn without_a_sink_every_token_is_unknown() {
        let (state, _dir) = state().await;
        let request = Request::get(format!("/push/{TOKEN}")).body(Body::empty()).unwrap();
        let response = router(state).oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn a_malformed_query_is_a_bad_request() {
        for query in ["status=sideways", "ping=-1", "ping=fast"] {
            let sink = Arc::default();
            let (status, _) = get(Arc::clone(&sink), &format!("/push/{TOKEN}?{query}")).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{query}");
            assert!(sink.0.lock().unwrap().is_empty(), "{query}");
        }
    }
}
