//! The ping check: ICMP echo requests to a host, up when any is answered.
//!
//! The socket is an unprivileged ICMP datagram socket where the kernel allows
//! one (Linux: the process's group is in `net.ipv4.ping_group_range`), and a
//! raw socket otherwise, which needs `CAP_NET_RAW`. When neither opens the
//! outcome is down and says how to allow one.

use std::{
    io,
    net::IpAddr,
    sync::atomic::{AtomicU16, Ordering},
    time::Duration,
};

use surge_ping::{Client, Config, ICMP, PingIdentifier, PingSequence};
use tokio::net::lookup_host;
use valycheck_core::{Outcome, PingCheck};

use crate::{down, up};

/// The echo payload; its content does not matter.
const PAYLOAD: [u8; 16] = [0; 16];

/// Tells concurrent pings apart on raw sockets, which see every echo reply.
static NEXT_IDENT: AtomicU16 = AtomicU16::new(1);

/// Sends `check.count` echo requests one after the other, each waiting up to
/// `timeout` for its reply. Up when at least one is answered, with the mean
/// round-trip time as latency.
pub(crate) async fn run(check: &PingCheck, timeout: Duration) -> Outcome {
    let ip = match resolve(&check.host).await {
        Ok(ip) => ip,
        Err(reason) => return down(reason),
    };
    let client = match Client::new(&config(ip)) {
        Ok(client) => client,
        Err(err) => return down(socket_error(&err)),
    };
    let ident = PingIdentifier(NEXT_IDENT.fetch_add(1, Ordering::Relaxed));
    let mut pinger = client.pinger(ip, ident).await;
    pinger.timeout(timeout);
    let mut rtts = Vec::new();
    let mut last_error = None;
    for seq in 0..check.count.get() {
        match pinger.ping(PingSequence(u16::from(seq)), &PAYLOAD).await {
            Ok((_reply, rtt)) => rtts.push(rtt),
            Err(err) => last_error = Some(err),
        }
    }
    match (mean(&rtts), last_error) {
        (Some(latency), _) => up(latency),
        (None, err) => down(format!(
            "no reply from {ip} to {} echo request(s): {}",
            check.count,
            err.map_or_else(|| "no error reported".to_owned(), |err| err.to_string())
        )),
    }
}

/// The address to ping: `host` itself when it is an IP address, else the
/// first address it resolves to.
async fn resolve(host: &str) -> Result<IpAddr, String> {
    if let Ok(ip) = host.parse() {
        return Ok(ip);
    }
    let mut addrs =
        lookup_host((host, 0)).await.map_err(|err| format!("cannot resolve {host}: {err}"))?;
    addrs.next().map(|addr| addr.ip()).ok_or_else(|| format!("{host} resolves to no address"))
}

/// An ICMP socket for `ip`'s family, datagram first; surge-ping falls back
/// to a raw socket when the datagram socket cannot be opened.
fn config(ip: IpAddr) -> Config {
    let kind = match ip {
        IpAddr::V4(_) => ICMP::V4,
        IpAddr::V6(_) => ICMP::V6,
    };
    Config::builder().kind(kind).build()
}

/// The reason for a socket that would not open, with the fix when the cause
/// is permissions.
fn socket_error(err: &io::Error) -> String {
    if err.kind() == io::ErrorKind::PermissionDenied {
        return format!(
            "not permitted to open an ICMP socket ({err}). Allow unprivileged ping with \
             `sysctl -w net.ipv4.ping_group_range=\"0 2147483647\"`, or grant the \
             binary CAP_NET_RAW (`setcap cap_net_raw+ep valycheck`; in Docker, \
             `--cap-add NET_RAW`)"
        );
    }
    format!("cannot open an ICMP socket: {err}")
}

/// The mean of `rtts`, or `None` when there are none.
fn mean(rtts: &[Duration]) -> Option<Duration> {
    let count = u32::try_from(rtts.len()).ok()?;
    let total = rtts.iter().try_fold(Duration::ZERO, |sum, rtt| sum.checked_add(*rtt))?;
    total.checked_div(count)
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU8;

    use valycheck_core::Verdict;

    use super::*;
    use crate::tests::reason;

    /// Pings the loopback address. Where the runner may open neither kind of
    /// ICMP socket, the test is skipped at run time, saying so, rather than
    /// failed: that is the environment, not the check.
    #[tokio::test]
    async fn loopback_answers() {
        let check = PingCheck { host: "127.0.0.1".into(), count: NonZeroU8::new(2).unwrap() };
        let outcome = run(&check, Duration::from_secs(2)).await;
        if let Verdict::Down { reason } = &outcome.verdict
            && reason.starts_with("not permitted")
        {
            eprintln!("skipped: this environment permits no ICMP socket: {reason}");
            return;
        }
        assert_eq!(outcome.verdict, Verdict::Up, "{outcome:?}");
        assert!(outcome.latency.is_some());
    }

    #[test]
    fn permission_denied_says_how_to_fix_it() {
        let err = io::Error::from(io::ErrorKind::PermissionDenied);
        let outcome = down(socket_error(&err));
        let reason = reason(&outcome);
        assert!(reason.starts_with("not permitted"), "{reason}");
        assert!(reason.contains("ping_group_range"), "{reason}");
        assert!(reason.contains("CAP_NET_RAW"), "{reason}");
    }

    #[test]
    fn other_socket_errors_are_reported_as_is() {
        let err = io::Error::other("boom");
        assert_eq!(socket_error(&err), "cannot open an ICMP socket: boom");
    }

    #[test]
    fn mean_of_round_trips() {
        let rtts = [Duration::from_millis(2), Duration::from_millis(4)];
        assert_eq!(mean(&rtts), Some(Duration::from_millis(3)));
        assert_eq!(mean(&[]), None);
    }
}
