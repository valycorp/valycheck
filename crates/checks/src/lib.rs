//! Check runners, one per check kind, each turning a check into an outcome.
//!
//! [`run`] is the one entry point: it dispatches on the check kind and never
//! fails, because a check that cannot even start (an unresolvable host, a
//! socket the process may not open) is a down outcome with the reason.
#![forbid(unsafe_code)]

#[cfg(test)]
mod container;
mod dns;
mod docker;
mod endpoint;
mod http;
mod mqtt;
mod ping;
mod quote;
mod redis;
mod smtp;
mod snmp;
mod sql;
mod tcp;
mod tls;
mod websocket;

use std::{
    convert::identity,
    fmt,
    future::Future,
    time::{Duration, Instant},
};

use jiff::Timestamp;
use tokio::time;
use valycheck_core::{Check, Outcome, Verdict};

/// How long a TCP connect, a DNS lookup, a Docker API call, an SNMP GET or a
/// whole ping run may take before the check counts as down.
///
/// A ping run's lookup and all its echo requests share this one deadline,
/// whatever its count, so a ping run takes at most this long plus the time to
/// open its socket. HTTP, database, MQTT, SMTP and WebSocket checks carry
/// their own timeout.
const DEFAULT_TIMEOUT: Duration = valycheck_core::DEFAULT_TIMEOUT.as_duration();

/// Runs `check` once and reports what it found.
///
/// Push checks are passive: the monitored service calls valycheck, so the
/// scheduler waits for that call instead of running the check. Running one
/// here is a caller bug and yields a down outcome saying so.
pub async fn run(check: &Check) -> Outcome {
    match check {
        Check::Http(http) => http::run(http).await,
        Check::Tcp(tcp) => tcp::run(tcp, DEFAULT_TIMEOUT).await,
        Check::Dns(dns) => dns::run(dns, DEFAULT_TIMEOUT).await,
        Check::Ping(ping) => ping::run(ping, DEFAULT_TIMEOUT).await,
        Check::Push(_) => down("push checks are passive: they wait for the push URL to be called"),
        Check::Postgres(db) => sql::postgres(db).await,
        Check::Mysql(db) => sql::mysql(db).await,
        Check::Redis(redis) => redis::run(redis).await,
        Check::Docker(docker) => docker::run(docker, DEFAULT_TIMEOUT).await,
        Check::Smtp(smtp) => smtp::run(smtp).await,
        Check::Snmp(snmp) => snmp::run(snmp, DEFAULT_TIMEOUT).await,
        Check::Mqtt(mqtt) => mqtt::run(mqtt).await,
        Check::WebSocket(ws) => websocket::run(ws).await,
    }
}

// The outcome helpers below stay in the crate root on purpose: they are the
// vocabulary every check module shares, and four short functions are not
// worth a module of their own.

/// A passing outcome that took `latency`.
const fn up(latency: Duration) -> Outcome {
    Outcome { verdict: Verdict::Up, latency: Some(latency), cert_expires_at: None }
}

/// A failing outcome, for `reason`.
fn down(reason: impl Into<String>) -> Outcome {
    Outcome {
        verdict: Verdict::Down { reason: reason.into() },
        latency: None,
        cert_expires_at: None,
    }
}

/// What a check's session learned of the server's TLS certificate: when it
/// expires, from the moment the handshake succeeds. `None` until then, and
/// always for a plain connection.
///
/// A session records the expiry here as soon as TLS is up instead of
/// returning it: the check's deadline can drop the session's future at any
/// point, and an outcome cut short then must still report the expiry, as
/// must one whose session failed after its handshake.
#[derive(Debug, Default)]
pub(crate) struct Certificate {
    pub(crate) expires_at: Option<Timestamp>,
}

impl Certificate {
    /// `outcome`, reporting the expiry recorded so far.
    pub(crate) fn reported_by(self, outcome: Outcome) -> Outcome {
        Outcome { cert_expires_at: self.expires_at, ..outcome }
    }
}

/// Runs `work` within `timeout`; the error is the down outcome. Its reason
/// is `work`'s error, or `timed out after ..` when the timeout passed first;
/// when `what` names the work, the reasons read `{what} failed: {error}` and
/// `{what} timed out after ..`.
async fn within<T, E: fmt::Display>(
    timeout: Duration,
    what: Option<&str>,
    work: impl Future<Output = Result<T, E>>,
) -> Result<T, Outcome> {
    match (time::timeout(timeout, work).await, what) {
        (Ok(Ok(value)), _) => Ok(value),
        (Ok(Err(err)), Some(what)) => Err(down(format!("{what} failed: {err}"))),
        (Ok(Err(err)), None) => Err(down(err.to_string())),
        (Err(_elapsed), Some(what)) => Err(down(format!("{what} timed out after {timeout:?}"))),
        (Err(_elapsed), None) => Err(down(format!("timed out after {timeout:?}"))),
    }
}

/// The outcome of `session`, cut short after `timeout`: up, with the time
/// since `start` as latency, when it ends well in time.
async fn finish<E: fmt::Display>(
    timeout: Duration,
    start: Instant,
    session: impl Future<Output = Result<(), E>>,
) -> Outcome {
    within(timeout, None, session).await.map_or_else(identity, |()| up(start.elapsed()))
}

#[cfg(test)]
mod tests {
    use valycheck_core::PushCheck;

    use super::*;

    /// The reason of a down outcome; panics on an up one.
    pub(crate) fn reason(outcome: &Outcome) -> &str {
        match &outcome.verdict {
            Verdict::Down { reason } => reason,
            Verdict::Up => panic!("expected a down outcome, got {outcome:?}"),
        }
    }

    #[tokio::test]
    async fn push_is_passive() {
        let check = Check::Push(PushCheck::new("t0ken-0123456789".into()).unwrap());
        assert!(reason(&run(&check).await).contains("passive"));
    }
}
