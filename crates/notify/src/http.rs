//! Posting to receivers over HTTP: one shared client, a timeout per request
//! and a bounded number of retries.
//!
//! reqwest runs on rustls with the ring provider, installed as the process
//! default when none is, as in the HTTP check. Redirects are not followed: a
//! receiver that answers with one is misconfigured, and the 3xx is reported
//! as a failed send like any other non-2xx status.

use std::{error::Error, fmt, sync::LazyLock, time::Duration};

use reqwest::{Client, RequestBuilder, Response, redirect};
use serde::Deserialize;

use crate::SendError;

/// How long one request may take when the receiver sets no `timeout`.
pub(crate) const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);

/// The wait before the first retry; it doubles for each one after.
pub(crate) const BACKOFF: Duration = Duration::from_secs(1);

/// How much of an error response's body the error message keeps.
const ERROR_BODY_CHARS: usize = 256;

/// How much of an error response's body is read at most: enough for
/// [`ERROR_BODY_CHARS`] characters of up to four bytes each. The rest is
/// never read, however much the receiver sends.
const ERROR_BODY_BYTES: usize = ERROR_BODY_CHARS * 4;

/// The client every receiver shares, built on first use.
static CLIENT: LazyLock<Result<Client, String>> = LazyLock::new(client);

fn client() -> Result<Client, String> {
    // The error only says a provider is installed already, which is kept.
    let _ = rustls::crypto::ring::default_provider().install_default();
    Client::builder().redirect(redirect::Policy::none()).build().map_err(describe)
}

/// How many times a failed send is tried again before it counts as failed:
/// 2 by default, at most [`Retries::MAX`].
///
/// Only a failure that may pass is retried: no response at all, a 5xx or a
/// 429. A dispatcher keeps few sends running at once, so retries are kept few.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(try_from = "u8")]
pub struct Retries(u8);

impl Retries {
    /// The most retries a receiver may ask for.
    pub const MAX: u8 = 5;

    /// The number of retries.
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

impl Default for Retries {
    fn default() -> Self {
        Self(2)
    }
}

impl TryFrom<u8> for Retries {
    type Error = TooManyRetries;

    fn try_from(retries: u8) -> Result<Self, Self::Error> {
        if retries > Self::MAX {
            return Err(TooManyRetries { retries, max: Self::MAX });
        }
        Ok(Self(retries))
    }
}

/// A retry count above [`Retries::MAX`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct TooManyRetries {
    /// The rejected count.
    pub retries: u8,
    /// The most allowed, [`Retries::MAX`].
    pub max: u8,
}

impl fmt::Display for TooManyRetries {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "retries {} is more than the maximum {}", self.retries, self.max)
    }
}

impl Error for TooManyRetries {}

/// Sends the request `request` builds, trying again up to `retries` times
/// after a transient failure, waiting `backoff` and then twice as long
/// each time.
///
/// # Errors
///
/// The last attempt's failure: [`SendError::Rejected`] for a non-2xx
/// answer, such as `HTTP 500 Internal Server Error` and the start of the
/// response body, [`SendError::Timeout`] or [`SendError::Transport`] for
/// none, with the number of attempts when there were several.
/// [`SendError::Setup`] when the HTTP client cannot be set up.
pub(crate) async fn post(
    request: impl Fn(&Client) -> RequestBuilder,
    retries: Retries,
    backoff: Duration,
) -> Result<(), SendError> {
    let client = CLIENT
        .as_ref()
        .map_err(|e| SendError::Setup(format!("cannot set up the HTTP client: {e}")))?;
    let mut wait = backoff;
    let mut attempt: u8 = 0;
    loop {
        attempt = attempt.saturating_add(1);
        let failure = match request(client).send().await {
            Ok(response) => match judge(response).await {
                Ok(()) => return Ok(()),
                Err(failure) => failure,
            },
            Err(err) => unanswered(err),
        };
        if !failure.is_transient() || attempt > retries.get() {
            return Err(after_attempts(failure, attempt));
        }
        tokio::time::sleep(wait).await;
        wait = wait.saturating_mul(2);
    }
}

/// `failure`, its message noting the `attempts` when there were several.
fn after_attempts(failure: SendError, attempts: u8) -> SendError {
    if attempts <= 1 {
        return failure;
    }
    let note = |message: String| format!("{message} (after {attempts} attempts)");
    match failure {
        SendError::Transport(message) => SendError::Transport(note(message)),
        SendError::Timeout(message) => SendError::Timeout(note(message)),
        SendError::Rejected { message, transient } => {
            SendError::Rejected { message: note(message), transient }
        }
        other => other,
    }
}

/// Success for a 2xx response, otherwise a rejection with its status and
/// the start of its body; transient for a 5xx or a 429.
async fn judge(response: Response) -> Result<(), SendError> {
    let status = response.status();
    if status.is_success() {
        return Ok(());
    }
    let transient = status.is_server_error() || status == reqwest::StatusCode::TOO_MANY_REQUESTS;
    let body = error_body(response).await;
    let message =
        if body.is_empty() { format!("HTTP {status}") } else { format!("HTTP {status}: {body}") };
    Err(SendError::Rejected { message, transient })
}

/// The first [`ERROR_BODY_CHARS`] characters of `response`'s body,
/// trimmed. At most [`ERROR_BODY_BYTES`] are read: a receiver that answers
/// with a huge or endless body costs no more than that. A body that breaks
/// off is cut where it broke.
async fn error_body(mut response: Response) -> String {
    let mut bytes = Vec::with_capacity(ERROR_BODY_BYTES);
    while bytes.len() < ERROR_BODY_BYTES {
        let Ok(Some(chunk)) = response.chunk().await else { break };
        let room = ERROR_BODY_BYTES.saturating_sub(bytes.len());
        bytes.extend_from_slice(chunk.get(..room).unwrap_or_else(|| chunk.as_ref()));
    }
    // A character cut at the byte cap shows as U+FFFD past the characters
    // kept, which are at least ERROR_BODY_CHARS before it.
    String::from_utf8_lossy(&bytes).trim().chars().take(ERROR_BODY_CHARS).collect()
}

/// A request that got no answer: timed out, or failed on the way.
fn unanswered(err: reqwest::Error) -> SendError {
    if err.is_timeout() {
        SendError::Timeout("request timed out".to_owned())
    } else {
        SendError::Transport(describe(err))
    }
}

/// `err` and its sources, outermost first: reqwest's own message rarely
/// says what went wrong. The URL is left out, as it may hold a secret.
fn describe(err: reqwest::Error) -> String {
    let err = err.without_url();
    let mut text = err.to_string();
    let mut source = err.source();
    while let Some(err) = source {
        text.push_str(": ");
        text.push_str(&err.to_string());
        source = err.source();
    }
    text
}

/// A local HTTP server for receiver tests: it records every request and
/// answers each with the next status it was given (200 once they run out).
#[cfg(test)]
pub(crate) mod fixture {
    use std::collections::VecDeque;
    use std::net::SocketAddr;
    use std::sync::{Arc, Mutex};

    use axum::Router;
    use axum::http::{HeaderMap, StatusCode, Uri};
    use tokio::net::TcpListener;

    /// One request the fixture received.
    #[derive(Debug, Clone)]
    pub(crate) struct Recorded {
        pub path: String,
        pub headers: HeaderMap,
        pub body: String,
    }

    impl Recorded {
        /// The header `name` as text; empty when absent.
        pub fn header(&self, name: &str) -> &str {
            self.headers.get(name).and_then(|v| v.to_str().ok()).unwrap_or_default()
        }

        /// The body as JSON.
        pub fn json(&self) -> serde_json::Value {
            serde_json::from_str(&self.body).unwrap()
        }
    }

    #[derive(Debug)]
    pub(crate) struct Fixture {
        pub addr: SocketAddr,
        requests: Arc<Mutex<Vec<Recorded>>>,
    }

    impl Fixture {
        /// `http://{addr}{path}`.
        pub fn url(&self, path: &str) -> String {
            format!("http://{}{path}", self.addr)
        }

        /// Every request received so far.
        pub fn requests(&self) -> Vec<Recorded> {
            self.requests.lock().unwrap().clone()
        }
    }

    /// Serves on a free local port, answering with `statuses` in order. A
    /// request to `/hang` never gets an answer.
    pub(crate) async fn serve(statuses: &[u16]) -> Fixture {
        let requests = Arc::new(Mutex::new(Vec::new()));
        let statuses: Arc<Mutex<VecDeque<u16>>> =
            Arc::new(Mutex::new(statuses.iter().copied().collect()));
        let seen = Arc::clone(&requests);
        let app = Router::new().fallback(move |uri: Uri, headers: HeaderMap, body: String| {
            let seen = Arc::clone(&seen);
            let statuses = Arc::clone(&statuses);
            async move {
                let path = uri.path().to_owned();
                seen.lock().unwrap().push(Recorded { path: path.clone(), headers, body });
                if path == "/hang" {
                    std::future::pending::<()>().await;
                }
                let status = statuses.lock().unwrap().pop_front().unwrap_or(200);
                (StatusCode::from_u16(status).unwrap(), format!("answered {status}"))
            }
        });
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Fixture { addr, requests }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retries_are_bounded() {
        assert_eq!(Retries::default().get(), 2);
        assert_eq!(Retries::try_from(5).unwrap().get(), 5);
        assert_eq!(Retries::try_from(6), Err(TooManyRetries { retries: 6, max: Retries::MAX }));
    }

    async fn post_to(url: &str, retries: u8) -> Result<(), SendError> {
        let retries = Retries::try_from(retries).unwrap();
        post(
            |client| client.post(url).timeout(Duration::from_millis(500)),
            retries,
            Duration::from_millis(1),
        )
        .await
    }

    #[tokio::test]
    async fn a_transient_failure_is_retried() {
        let server = fixture::serve(&[503, 429]).await;
        post_to(&server.url("/"), 2).await.unwrap();
        assert_eq!(server.requests().len(), 3);
    }

    #[tokio::test]
    async fn retries_stop_at_the_bound() {
        let server = fixture::serve(&[500, 502, 503]).await;
        let err = post_to(&server.url("/"), 1).await.unwrap_err();
        let message = "HTTP 502 Bad Gateway: answered 502 (after 2 attempts)".to_owned();
        assert_eq!(err, SendError::Rejected { message, transient: true });
        assert_eq!(server.requests().len(), 2);
    }

    #[tokio::test]
    async fn a_client_error_is_not_retried() {
        let server = fixture::serve(&[404]).await;
        let err = post_to(&server.url("/"), 2).await.unwrap_err();
        let message = "HTTP 404 Not Found: answered 404".to_owned();
        assert_eq!(err, SendError::Rejected { message, transient: false });
        assert_eq!(server.requests().len(), 1);
    }

    #[tokio::test]
    async fn a_redirect_is_a_failure() {
        let server = fixture::serve(&[302]).await;
        let err = post_to(&server.url("/"), 2).await.unwrap_err().to_string();
        assert!(err.starts_with("HTTP 302 Found"), "{err}");
    }

    #[tokio::test]
    async fn a_timeout_is_a_failure() {
        let server = fixture::serve(&[]).await;
        let err = post_to(&server.url("/hang"), 0).await.unwrap_err();
        assert_eq!(err, SendError::Timeout("request timed out".to_owned()));
    }

    #[tokio::test]
    async fn an_endless_error_body_is_read_only_up_to_the_cap() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        // Answers 500 and then sends its body for as long as anyone reads.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = [0; 4096];
            let _ = stream.read(&mut request).await.unwrap();
            let head = "HTTP/1.1 500 Internal Server Error\r\nconnection: close\r\n\r\n";
            stream.write_all(head.as_bytes()).await.unwrap();
            let chunk = vec![b'x'; 65_536];
            let mut sent: usize = 0;
            while stream.write_all(&chunk).await.is_ok() {
                sent = sent.saturating_add(chunk.len());
            }
            sent
        });
        // Read to the end, the body would outlast this timeout and the
        // message would say so.
        let err = post(
            |client| client.post(&url).timeout(Duration::from_secs(5)),
            Retries::try_from(0).unwrap(),
            Duration::from_millis(1),
        )
        .await
        .unwrap_err();
        let body = "x".repeat(ERROR_BODY_CHARS);
        let message = format!("HTTP 500 Internal Server Error: {body}");
        assert_eq!(err, SendError::Rejected { message, transient: true });
        // The client hung up long before the server ran out of body.
        let sent = tokio::time::timeout(Duration::from_secs(10), server).await.unwrap().unwrap();
        assert!(sent < 67_108_864, "{sent} bytes sent");
    }
}
