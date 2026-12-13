//! Check runners, one per check kind, each turning a check into an outcome.
//!
//! [`run`] never fails: a check that cannot even start is a down outcome with the reason.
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

/// The timeout of checks that carry none of their own (TCP, DNS, Docker, SNMP, ping).
const DEFAULT_TIMEOUT: Duration = valycheck_core::DEFAULT_TIMEOUT.as_duration();

/// Runs `check` once; a push check (passive) is a caller bug and yields a down outcome.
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

const fn up(latency: Duration) -> Outcome {
    Outcome { verdict: Verdict::Up, latency: Some(latency), cert_expires_at: None }
}

fn down(reason: impl Into<String>) -> Outcome {
    Outcome {
        verdict: Verdict::Down { reason: reason.into() },
        latency: None,
        cert_expires_at: None,
    }
}

/// The server's TLS certificate expiry, recorded once the handshake succeeds.
///
/// Recorded, not returned, so an outcome cut short by the deadline still reports it.
#[derive(Debug, Default)]
pub(crate) struct Certificate {
    pub(crate) expires_at: Option<Timestamp>,
}

impl Certificate {
    pub(crate) fn reported_by(self, outcome: Outcome) -> Outcome {
        Outcome { cert_expires_at: self.expires_at, ..outcome }
    }
}

/// Runs `work` within `timeout`, turning an error or the timeout into a down outcome.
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

/// The outcome of `session`, cut short after `timeout`; latency counts from `start`.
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
