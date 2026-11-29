//! Posting to receivers over HTTP: one shared client, a timeout per request
//! and a bounded number of retries.
//!
//! reqwest runs on rustls with the ring provider, installed as the process
//! default when none is, as in the HTTP check. Redirects are not followed: a
//! receiver that answers with one is misconfigured, and the 3xx is reported
//! as a failed send like any other non-2xx status.

use std::{error::Error, sync::LazyLock, time::Duration};

use reqwest::{Client, RequestBuilder, Response, redirect};
use serde::Deserialize;

/// How long one request may take when the receiver sets no `timeout`.
pub(crate) const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);

/// The wait before the first retry; it doubles for each one after.
pub(crate) const BACKOFF: Duration = Duration::from_secs(1);

/// How much of an error response's body the error message keeps.
const ERROR_BODY_CHARS: usize = 256;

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
/// 429. Sends run one at a time in the dispatcher, so retries are kept few.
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
    type Error = String;

    fn try_from(retries: u8) -> Result<Self, Self::Error> {
        if retries > Self::MAX {
            return Err(format!("retries {retries} is more than the maximum {}", Self::MAX));
        }
        Ok(Self(retries))
    }
}

/// Why one attempt failed, and whether trying again may help.
struct Failure {
    message: String,
    transient: bool,
}

/// Sends the request `request` builds, trying again up to `retries` times
/// after a transient failure, waiting `backoff` and then twice as long
/// each time.
///
/// # Errors
///
/// The last attempt's failure, such as `HTTP 500 Internal Server Error`
/// and the start of the response body, with the number of attempts when
/// there were several.
pub(crate) async fn post(
    request: impl Fn(&Client) -> RequestBuilder,
    retries: Retries,
    backoff: Duration,
) -> Result<(), String> {
    let client = CLIENT.as_ref().map_err(|e| format!("cannot set up the HTTP client: {e}"))?;
    let mut wait = backoff;
    let mut attempt: u8 = 0;
    loop {
        attempt = attempt.saturating_add(1);
        let failure = match request(client).send().await {
            Ok(response) => match judge(response).await {
                Ok(()) => return Ok(()),
                Err(failure) => failure,
            },
            Err(err) => Failure { message: describe(err), transient: true },
        };
        if !failure.transient || attempt > retries.get() {
            return Err(if attempt > 1 {
                format!("{} (after {attempt} attempts)", failure.message)
            } else {
                failure.message
            });
        }
        tokio::time::sleep(wait).await;
        wait = wait.saturating_mul(2);
    }
}

/// Success for a 2xx response, otherwise its status and the start of its
/// body.
async fn judge(response: Response) -> Result<(), Failure> {
    let status = response.status();
    if status.is_success() {
        return Ok(());
    }
    let transient = status.is_server_error() || status == reqwest::StatusCode::TOO_MANY_REQUESTS;
    let body = response.text().await.unwrap_or_default();
    let body: String = body.trim().chars().take(ERROR_BODY_CHARS).collect();
    let message =
        if body.is_empty() { format!("HTTP {status}") } else { format!("HTTP {status}: {body}") };
    Err(Failure { message, transient })
}

/// `err` and its sources, outermost first: reqwest's own message rarely
/// says what went wrong. The URL is left out, as it may hold a secret.
fn describe(err: reqwest::Error) -> String {
    if err.is_timeout() {
        return "request timed out".to_owned();
    }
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
        assert!(Retries::try_from(6).unwrap_err().contains("maximum 5"));
    }

    async fn post_to(url: &str, retries: u8) -> Result<(), String> {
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
        assert_eq!(err, "HTTP 502 Bad Gateway: answered 502 (after 2 attempts)");
        assert_eq!(server.requests().len(), 2);
    }

    #[tokio::test]
    async fn a_client_error_is_not_retried() {
        let server = fixture::serve(&[404]).await;
        let err = post_to(&server.url("/"), 2).await.unwrap_err();
        assert_eq!(err, "HTTP 404 Not Found: answered 404");
        assert_eq!(server.requests().len(), 1);
    }

    #[tokio::test]
    async fn a_redirect_is_a_failure() {
        let server = fixture::serve(&[302]).await;
        let err = post_to(&server.url("/"), 2).await.unwrap_err();
        assert!(err.starts_with("HTTP 302 Found"), "{err}");
    }

    #[tokio::test]
    async fn a_timeout_is_a_failure() {
        let server = fixture::serve(&[]).await;
        let err = post_to(&server.url("/hang"), 0).await.unwrap_err();
        assert_eq!(err, "request timed out");
    }
}
