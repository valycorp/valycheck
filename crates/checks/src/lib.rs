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
mod http;
mod mqtt;
mod ping;
mod redis;
mod smtp;
mod snmp;
mod sql;
mod tcp;
mod tls;
mod websocket;

use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use valycheck_core::{Check, Outcome, Verdict};
use x509_cert::{Certificate, der::Decode};

/// How long a TCP connect, a DNS lookup, one ICMP echo, a Docker API call or
/// an SNMP GET may take before the check counts as down. HTTP, database, MQTT,
/// SMTP and WebSocket checks carry their own timeout.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);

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

/// When the DER-encoded certificate `der` expires; `None` when it does not
/// parse.
fn not_after(der: &[u8]) -> Option<Timestamp> {
    let cert = Certificate::from_der(der).ok()?;
    let since_epoch: Duration = cert.tbs_certificate().validity().not_after.to_unix_duration();
    Timestamp::from_duration(SignedDuration::try_from(since_epoch).ok()?).ok()
}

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
        let check = Check::Push(PushCheck { token: "t".into(), grace: None });
        assert!(reason(&run(&check).await).contains("passive"));
    }
}
