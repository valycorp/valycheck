//! Check runners, one per check kind, each turning a check into an outcome.
//!
//! [`run`] is the one entry point: it dispatches on the check kind and never
//! fails, because a check that cannot even start (an unresolvable host, a
//! socket the process may not open) is a down outcome with the reason.
#![forbid(unsafe_code)]

mod dns;
mod ping;
mod tcp;

use std::time::Duration;

use valycheck_core::{Check, Outcome, Verdict};

/// How long a TCP connect, a DNS lookup or one ICMP echo may take before the
/// check counts as down. HTTP checks carry their own timeout.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);

/// Runs `check` once and reports what it found.
///
/// Push checks are passive: the monitored service calls valycheck, so the
/// scheduler waits for that call instead of running the check. Running one
/// here is a caller bug and yields a down outcome saying so.
pub async fn run(check: &Check) -> Outcome {
    match check {
        Check::Http(_) => down("the HTTP check is not implemented yet"),
        Check::Tcp(tcp) => tcp::run(tcp, DEFAULT_TIMEOUT).await,
        Check::Dns(dns) => dns::run(dns, DEFAULT_TIMEOUT).await,
        Check::Ping(ping) => ping::run(ping, DEFAULT_TIMEOUT).await,
        Check::Push(_) => down("push checks are passive: they wait for the push URL to be called"),
    }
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
    use std::collections::BTreeMap;

    use valycheck_core::{HttpCheck, Interval, Method, PushCheck, TlsPolicy};

    use super::*;

    /// The reason of a down outcome; panics on an up one.
    pub(crate) fn reason(outcome: &Outcome) -> &str {
        match &outcome.verdict {
            Verdict::Down { reason } => reason,
            Verdict::Up => panic!("expected a down outcome, got {outcome:?}"),
        }
    }

    #[tokio::test]
    async fn http_is_not_implemented_yet() {
        let check = Check::Http(HttpCheck {
            url: "http://127.0.0.1/".into(),
            method: Method::Get,
            headers: BTreeMap::new(),
            timeout: Interval::new(Duration::from_secs(1)).unwrap(),
            tls: TlsPolicy::Verify,
            assertions: Vec::new(),
        });
        assert!(reason(&run(&check).await).contains("not implemented"));
    }

    #[tokio::test]
    async fn push_is_passive() {
        let check = Check::Push(PushCheck { token: "t".into(), grace: None });
        assert!(reason(&run(&check).await).contains("passive"));
    }
}
