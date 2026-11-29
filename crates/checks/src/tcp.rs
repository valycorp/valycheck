//! The TCP check: a connection to `host:port` opens within the timeout.

use std::time::{Duration, Instant};

use tokio::{net::TcpStream, time};
use valycheck_core::{Outcome, TcpCheck};

use crate::{down, up};

/// Connects to the check's `host:port`, resolving the host first, and closes
/// the connection at once. Up when the handshake completes within `timeout`.
pub(crate) async fn run(check: &TcpCheck, timeout: Duration) -> Outcome {
    let target = format!("{}:{}", check.host, check.port);
    let start = Instant::now();
    match time::timeout(timeout, TcpStream::connect((check.host.as_str(), check.port))).await {
        Ok(Ok(_stream)) => up(start.elapsed()),
        Ok(Err(err)) => down(format!("connecting to {target} failed: {err}")),
        Err(_elapsed) => down(format!("connecting to {target} timed out after {timeout:?}")),
    }
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;

    use tokio::net::{TcpListener, TcpSocket};
    use valycheck_core::Verdict;

    use super::*;
    use crate::tests::reason;

    const SHORT: Duration = Duration::from_millis(300);

    fn check(addr: SocketAddr) -> TcpCheck {
        TcpCheck { host: addr.ip().to_string(), port: addr.port() }
    }

    #[tokio::test]
    async fn open_port_is_up() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let outcome = run(&check(listener.local_addr().unwrap()), SHORT).await;
        assert_eq!(outcome.verdict, Verdict::Up);
        assert!(outcome.latency.is_some());
    }

    #[tokio::test]
    async fn closed_port_is_down() {
        let addr = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap();
        // The listener is dropped: nothing listens on `addr` any more.
        let outcome = run(&check(addr), SHORT).await;
        assert!(reason(&outcome).contains("failed"), "{outcome:?}");
    }

    /// A listener whose accept queue is full drops further SYNs, so a new
    /// connection neither completes nor is refused: it times out.
    #[tokio::test]
    async fn unanswered_connect_times_out() {
        let socket = TcpSocket::new_v4().unwrap();
        socket.bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let listener = socket.listen(1).unwrap();
        let addr = listener.local_addr().unwrap();
        // Connect until one attempt hangs; holding the streams keeps the queue full.
        let mut held = Vec::new();
        while let Ok(stream) = time::timeout(SHORT, TcpStream::connect(addr)).await {
            held.push(stream.unwrap());
            assert!(held.len() < 64, "the accept queue never filled");
        }
        let outcome = run(&check(addr), SHORT).await;
        assert!(reason(&outcome).contains("timed out"), "{outcome:?}");
    }
}
