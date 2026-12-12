//! The Docker check: the Docker Engine API reports the container running,
//! and healthy when it has a health check.
//!
//! The API is plain HTTP/1.1 over the daemon's Unix socket or a TCP port,
//! spoken with hyper's one-connection client: one `GET
//! /containers/{name}/json` per run on a fresh connection.

use std::{
    fmt,
    time::{Duration, Instant},
};

use http_body_util::{BodyExt, Empty, Limited};
use hyper::{
    Request, StatusCode,
    body::Bytes,
    header::{CONNECTION, HOST},
};
use hyper_util::rt::TokioIo;
use serde::Deserialize;
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::{TcpStream, UnixStream},
};
use valycheck_core::{DockerCheck, DockerHost, Outcome};

use crate::{down, quote, up, within};

/// The most of a response body read; an inspect answer is a few KiB.
const MAX_BODY: usize = 1 << 20;

/// The most of a Docker error message quoted in a down reason.
const MAX_MESSAGE: usize = 256;

/// Inspects the check's container. Up when it is running and its health,
/// if it has a health check, is `healthy`; a container still `starting` is
/// down, so the monitor's retries decide how long it may take.
pub(crate) async fn run(check: &DockerCheck, timeout: Duration) -> Outcome {
    let start = Instant::now();
    let what = format!("asking Docker at {}", check.host);
    let answer = match within(timeout, Some(&what), inspect(check)).await {
        Ok(answer) => answer,
        Err(outcome) => return outcome,
    };
    let latency = start.elapsed();
    match failure(check, &answer) {
        None => up(latency),
        Some(reason) => down(reason),
    }
}

/// Why the Docker API could not be asked.
#[derive(Debug)]
enum Error {
    Connect(std::io::Error),
    Http(hyper::Error),
    Request(hyper::http::Error),
    Body(Box<dyn std::error::Error + Send + Sync>),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Connect(err) => write!(f, "connecting: {err}"),
            Self::Http(err) => write!(f, "{err}"),
            Self::Request(err) => write!(f, "building the request: {err}"),
            Self::Body(err) => write!(f, "reading the answer: {err}"),
        }
    }
}

impl std::error::Error for Error {}

/// What the API answered: its status and body.
///
/// It has no `Debug` on purpose: the body is the container's whole inspect
/// document, `Config.Env` included, so it holds the container's secrets.
struct Answer {
    status: StatusCode,
    body: Bytes,
}

async fn inspect(check: &DockerCheck) -> Result<Answer, Error> {
    // The name's characters are checked in core, so it needs no escaping.
    let path = format!("/containers/{}/json", check.container);
    match &check.host {
        DockerHost::Unix(socket) => {
            let stream = UnixStream::connect(socket.path()).await.map_err(Error::Connect)?;
            get(stream, "docker", &path).await
        }
        DockerHost::Tcp(address) => {
            let stream = TcpStream::connect(address.as_str()).await.map_err(Error::Connect)?;
            get(stream, address.as_str(), &path).await
        }
    }
}

/// Sends `GET path` over `stream` and reads the whole answer.
async fn get<S>(stream: S, authority: &str, path: &str) -> Result<Answer, Error>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (mut sender, connection) =
        hyper::client::conn::http1::handshake(TokioIo::new(stream)).await.map_err(Error::Http)?;
    let request = Request::get(path)
        .header(HOST, authority)
        .header(CONNECTION, "close")
        .body(Empty::<Bytes>::new())
        .map_err(Error::Request)?;
    let exchange = async move {
        let response = sender.send_request(request).await.map_err(Error::Http)?;
        let status = response.status();
        let body = Limited::new(response.into_body(), MAX_BODY)
            .collect()
            .await
            .map_err(Error::Body)?
            .to_bytes();
        Ok(Answer { status, body })
    };
    // The connection is driven alongside the exchange; it ends once the
    // exchange has dropped the sender. A connection error also fails the
    // exchange, which reports it.
    let (answer, _connection) = tokio::join!(exchange, connection);
    answer
}

/// The part of `GET /containers/{name}/json` the check reads.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Inspect {
    state: State,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct State {
    status: String,
    running: bool,
    health: Option<Health>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Health {
    status: String,
}

/// The API's error body: `{"message": "..."}`.
#[derive(Debug, Deserialize)]
struct ApiError {
    message: String,
}

/// Why the answer does not show a running, healthy container, if it does not.
fn failure(check: &DockerCheck, answer: &Answer) -> Option<String> {
    let container = &check.container;
    if !answer.status.is_success() {
        let what = match answer.status {
            StatusCode::NOT_FOUND => format!("no container {container}"),
            status => format!("Docker answered {status} for {container}"),
        };
        // A body that is not Docker's error, such as a proxy's page, gives
        // no message, and the reason ends with what was asked.
        let message = serde_json::from_slice::<ApiError>(&answer.body)
            .ok()
            .map(|e| e.message)
            .filter(|message| !message.is_empty());
        return Some(match message {
            Some(message) => format!("{what}: {}", quote::cut(&message, MAX_MESSAGE)),
            None => what,
        });
    }
    let state = match serde_json::from_slice::<Inspect>(&answer.body) {
        Ok(inspect) => inspect.state,
        Err(err) => return Some(format!("Docker's answer for {container} did not parse: {err}")),
    };
    // Docker reports paused and restarting containers as running too.
    if !state.running || state.status != "running" {
        return Some(format!(
            "container {container} is {}",
            quote::cut(&state.status, MAX_MESSAGE)
        ));
    }
    match state.health.map(|h| h.status) {
        Some(status) if !matches!(status.as_str(), "healthy" | "none") => Some(format!(
            "container {container} is running but {}",
            quote::cut(&status, MAX_MESSAGE)
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::{TcpListener, UnixListener},
        time,
    };
    use valycheck_core::{ContainerName, Verdict};

    use super::*;
    use crate::tests::reason;

    const SHORT: Duration = Duration::from_millis(500);

    /// A mock Docker API: answers every request with `status` and `body`,
    /// after `delay`, and records the request heads it saw.
    #[derive(Clone, Default)]
    struct Mock {
        status: u16,
        body: String,
        delay: Duration,
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl Mock {
        /// The request heads seen so far.
        fn seen(&self) -> Vec<String> {
            self.seen.lock().unwrap().clone()
        }

        fn new(status: u16, body: &str) -> Self {
            Self { status, body: body.to_owned(), ..Self::default() }
        }

        async fn answer<S: AsyncRead + AsyncWrite + Unpin>(self, mut stream: S) {
            let mut head = Vec::new();
            let mut buf = [0_u8; 1024];
            while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                match stream.read(&mut buf).await {
                    Ok(0) | Err(_) => return,
                    Ok(n) => head.extend_from_slice(&buf[..n]),
                }
            }
            self.seen.lock().unwrap().push(String::from_utf8_lossy(&head).into_owned());
            time::sleep(self.delay).await;
            let response = format!(
                "HTTP/1.1 {} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                self.status,
                self.body.len(),
                self.body
            );
            let _ = stream.write_all(response.as_bytes()).await;
        }

        /// Serves on a Unix socket in a new temporary directory.
        fn unix(&self) -> (tempfile::TempDir, DockerHost) {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("docker.sock");
            let listener = UnixListener::bind(&path).unwrap();
            let mock = self.clone();
            tokio::spawn(async move {
                while let Ok((stream, _)) = listener.accept().await {
                    tokio::spawn(mock.clone().answer(stream));
                }
            });
            (dir, DockerHost::unix(&path).unwrap())
        }

        /// Serves on a local TCP port.
        async fn tcp(&self) -> DockerHost {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap().to_string();
            let mock = self.clone();
            tokio::spawn(async move {
                while let Ok((stream, _)) = listener.accept().await {
                    tokio::spawn(mock.clone().answer(stream));
                }
            });
            format!("tcp://{address}").parse().unwrap()
        }
    }

    fn check(container: &str, host: DockerHost) -> DockerCheck {
        DockerCheck { container: container.parse::<ContainerName>().unwrap(), host }
    }

    fn state(status: &str, running: bool, health: Option<&str>) -> String {
        let health =
            health.map_or_else(String::new, |h| format!(r#","Health":{{"Status":"{h}"}}"#));
        format!(r#"{{"Id":"0f3c","State":{{"Status":"{status}","Running":{running}{health}}}}}"#)
    }

    async fn run_unix(mock: &Mock, container: &str) -> Outcome {
        let (_dir, host) = mock.unix();
        run(&check(container, host), SHORT).await
    }

    #[tokio::test]
    async fn a_running_container_without_health_check_is_up() {
        let mock = Mock::new(200, &state("running", true, None));
        let outcome = run_unix(&mock, "web").await;
        assert_eq!(outcome.verdict, Verdict::Up);
        assert!(outcome.latency.is_some());
        let seen = mock.seen();
        assert!(seen[0].starts_with("GET /containers/web/json HTTP/1.1\r\n"), "{seen:?}");
        assert!(seen[0].to_ascii_lowercase().contains("host: docker\r\n"), "{seen:?}");
    }

    #[tokio::test]
    async fn a_healthy_container_is_up() {
        let mock = Mock::new(200, &state("running", true, Some("healthy")));
        assert_eq!(run_unix(&mock, "web").await.verdict, Verdict::Up);
    }

    #[tokio::test]
    async fn an_unhealthy_or_starting_container_is_down() {
        for health in ["unhealthy", "starting"] {
            let mock = Mock::new(200, &state("running", true, Some(health)));
            let outcome = run_unix(&mock, "web").await;
            assert_eq!(reason(&outcome), format!("container web is running but {health}"));
        }
    }

    #[tokio::test]
    async fn a_stopped_container_is_down() {
        let mock = Mock::new(200, &state("exited", false, None));
        assert_eq!(reason(&run_unix(&mock, "web").await), "container web is exited");
    }

    #[tokio::test]
    async fn a_paused_or_restarting_container_is_down() {
        for status in ["paused", "restarting"] {
            let mock = Mock::new(200, &state(status, true, None));
            let outcome = run_unix(&mock, "web").await;
            assert_eq!(reason(&outcome), format!("container web is {status}"));
        }
    }

    #[tokio::test]
    async fn a_missing_container_is_down_with_dockers_message() {
        let mock = Mock::new(404, r#"{"message":"No such container: web"}"#);
        assert_eq!(
            reason(&run_unix(&mock, "web").await),
            "no container web: No such container: web"
        );
    }

    #[tokio::test]
    async fn an_api_error_or_garbage_is_down() {
        let mock = Mock::new(500, "not json");
        let outcome = run_unix(&mock, "web").await;
        assert_eq!(reason(&outcome), "Docker answered 500 Internal Server Error for web");
        // A reverse proxy in front of the daemon answers without Docker's body.
        let mock = Mock::new(404, "not json");
        assert_eq!(reason(&run_unix(&mock, "web").await), "no container web");
        let mock = Mock::new(200, "{}");
        let outcome = run_unix(&mock, "web").await;
        assert!(reason(&outcome).contains("did not parse"), "{outcome:?}");
    }

    #[tokio::test]
    async fn an_answer_over_the_body_limit_is_down() {
        // Padded with JSON whitespace: a body of exactly the limit is read
        // and parsed, one byte more is not.
        let mut at_limit = state("running", true, None);
        at_limit.extend(std::iter::repeat_n(' ', MAX_BODY - at_limit.len()));
        assert_eq!(at_limit.len(), MAX_BODY);
        let outcome = run_unix(&Mock::new(200, &at_limit), "web").await;
        assert_eq!(outcome.verdict, Verdict::Up, "{outcome:?}");

        let over = format!("{at_limit} ");
        let outcome = run_unix(&Mock::new(200, &over), "web").await;
        let reason = reason(&outcome);
        assert!(reason.starts_with("asking Docker at "), "{reason}");
        assert!(reason.contains(" failed: reading the answer: "), "{reason}");
    }

    #[tokio::test]
    async fn a_missing_socket_is_down() {
        let dir = tempfile::tempdir().unwrap();
        let host = DockerHost::unix(&dir.path().join("absent.sock")).unwrap();
        let outcome = run(&check("web", host), SHORT).await;
        assert!(reason(&outcome).contains("connecting:"), "{outcome:?}");
    }

    #[tokio::test]
    async fn a_slow_daemon_times_out() {
        let mock = Mock { delay: SHORT * 4, ..Mock::new(200, &state("running", true, None)) };
        let outcome = run_unix(&mock, "web").await;
        assert!(reason(&outcome).contains("timed out"), "{outcome:?}");
    }

    #[tokio::test]
    async fn tcp_hosts_are_asked_too() {
        let mock = Mock::new(200, &state("running", true, Some("healthy")));
        let host = mock.tcp().await;
        let address = host.to_string().replace("tcp://", "");
        assert_eq!(run(&check("web", host), SHORT).await.verdict, Verdict::Up);
        let seen = mock.seen();
        assert!(seen[0].to_ascii_lowercase().contains(&format!("host: {address}\r\n")), "{seen:?}");
    }

    #[tokio::test]
    async fn a_long_message_is_marked_as_cut() {
        let message = "x".repeat(MAX_MESSAGE.saturating_add(1));
        let mock = Mock::new(404, &format!(r#"{{"message":"{message}"}}"#));
        let kept = "x".repeat(MAX_MESSAGE);
        assert_eq!(reason(&run_unix(&mock, "web").await), format!("no container web: {kept}…"));
    }
}
