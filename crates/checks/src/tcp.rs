//! The TCP check: a connection to `host:port` opens within the timeout.

use std::{
    convert::identity,
    time::{Duration, Instant},
};

use tokio::net::TcpStream;
use valycheck_core::{Outcome, TcpCheck};

use crate::{quote, up, within};

/// Connects to the check's `host:port`, resolving the host first, and closes
/// the connection at once. Up when the handshake completes within `timeout`.
pub(crate) async fn run(check: &TcpCheck, timeout: Duration) -> Outcome {
    let what = format!("connecting to {}", quote::address(check.host.as_str(), check.port));
    let start = Instant::now();
    let connect = TcpStream::connect((check.host.as_str(), check.port));
    within(timeout, Some(&what), connect).await.map_or_else(identity, |_stream| up(start.elapsed()))
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;

    use tokio::{
        net::{TcpListener, TcpSocket},
        time,
    };
    use valycheck_core::Verdict;

    use super::*;
    use crate::tests::reason;

    const SHORT: Duration = Duration::from_millis(300);

    fn check(addr: SocketAddr) -> TcpCheck {
        TcpCheck { host: addr.ip().to_string().parse().unwrap(), port: addr.port() }
    }

    #[tokio::test]
    async fn open_port_is_up() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let outcome = run(&check(listener.local_addr().unwrap()), SHORT).await;
        assert_eq!(outcome.verdict, Verdict::Up);
        assert!(outcome.latency.is_some());
    }

    /// The reason names an IPv6 target in brackets, so its port stands
    /// apart. Whether the host has IPv6 at all does not matter: a refusal, an
    /// unreachable network and a timeout all name the target.
    #[tokio::test]
    async fn an_ipv6_target_is_named_in_brackets() {
        let port = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port();
        let outcome = run(&TcpCheck { host: "::1".parse().unwrap(), port }, SHORT).await;
        let reason = reason(&outcome);
        assert!(reason.starts_with(&format!("connecting to [::1]:{port} ")), "{reason}");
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
    ///
    /// Some kernels (macOS under load) refuse or reset a connect to a full
    /// queue instead of dropping it. There is then no unanswered connect to
    /// time out, and the test is skipped at run time, saying so.
    #[tokio::test]
    async fn unanswered_connect_times_out() {
        let socket = TcpSocket::new_v4().unwrap();
        socket.bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let listener = socket.listen(1).unwrap();
        let addr = listener.local_addr().unwrap();
        // Connect until one attempt hangs; holding the streams keeps the queue full.
        let mut held = Vec::new();
        loop {
            match time::timeout(SHORT, TcpStream::connect(addr)).await {
                Ok(Ok(stream)) => held.push(stream),
                Ok(Err(err)) => return skip(&err.to_string()),
                Err(_elapsed) => break,
            }
            assert!(held.len() < 64, "the accept queue never filled");
        }
        let outcome = run(&check(addr), SHORT).await;
        let reason = reason(&outcome);
        if reason.contains("timed out") {
            return;
        }
        // The probe above hung, but this connect was answered with a refusal.
        assert!(reason.starts_with(&format!("connecting to {addr} failed")), "{outcome:?}");
        skip(reason);
    }

    fn skip(refusal: &str) {
        eprintln!("skipped: this kernel refuses connects to a full accept queue: {refusal}");
    }
}
