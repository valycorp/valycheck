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

use surge_ping::{Client, Config, ICMP, IcmpPacket, PingIdentifier, PingSequence};
use tokio::{net::lookup_host, time};
use valycheck_core::{Outcome, PingCheck};

use crate::{down, up};

/// The ICMP type of an echo reply, for IPv4 and for IPv6.
const ECHO_REPLY_V4: u8 = 0;
const ECHO_REPLY_V6: u8 = 129;

/// The echo payload; its content does not matter.
const PAYLOAD: [u8; 16] = [0; 16];

/// Tells concurrent pings apart on raw sockets, which see every echo reply.
static NEXT_IDENT: AtomicU16 = AtomicU16::new(1);

/// Resolves the host within `timeout`, then sends `check.count` echo requests
/// one after the other, each waiting up to `timeout` for its reply. Up when at
/// least one is answered, with the mean round-trip time as latency.
pub(crate) async fn run(check: &PingCheck, timeout: Duration) -> Outcome {
    let ip = match resolve(&check.host, timeout).await {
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
            Ok((reply, rtt)) => match not_echo_reply(&reply) {
                None => rtts.push(rtt),
                Some(reason) => last_error = Some(reason),
            },
            Err(err) => last_error = Some(err.to_string()),
        }
    }
    match (mean(&rtts), last_error) {
        (Some(latency), _) => up(latency),
        (None, err) => down(format!(
            "no reply from {ip} to {} echo request(s): {}",
            check.count,
            err.unwrap_or_else(|| "no error reported".to_owned())
        )),
    }
}

/// Why `reply` does not answer an echo request, or `None` when it is an echo
/// reply. surge-ping also hands back the ICMP errors a router sends about the
/// request (destination unreachable, time exceeded); those are failed probes.
fn not_echo_reply(reply: &IcmpPacket) -> Option<String> {
    let (kind, code, echo_reply, from) = match reply {
        IcmpPacket::V4(packet) => (
            packet.get_icmp_type().0,
            packet.get_icmp_code().0,
            ECHO_REPLY_V4,
            IpAddr::V4(packet.get_source()),
        ),
        IcmpPacket::V6(packet) => (
            packet.get_icmpv6_type().0,
            packet.get_icmpv6_code().0,
            ECHO_REPLY_V6,
            IpAddr::V6(packet.get_source()),
        ),
    };
    (kind != echo_reply).then(|| format!("ICMP type {kind} code {code} from {from}"))
}

/// The address to ping: `host` itself when it is an IP address, else the
/// first address it resolves to within `timeout`.
async fn resolve(host: &str, timeout: Duration) -> Result<IpAddr, String> {
    if let Ok(ip) = host.parse() {
        return Ok(ip);
    }
    let mut addrs = time::timeout(timeout, lookup_host((host, 0)))
        .await
        .map_err(|_elapsed| format!("lookup of {host} timed out after {timeout:?}"))?
        .map_err(|err| format!("cannot resolve {host}: {err}"))?;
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
    use std::{net::Ipv6Addr, num::NonZeroU8};

    use surge_ping::Icmpv6Packet;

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

    /// An IPv6 ICMP message of `kind` and `code` quoting an echo request to
    /// `target`, as a router sends it; for an echo reply the quote is ignored.
    fn icmpv6(kind: u8, code: u8, target: Ipv6Addr) -> Vec<u8> {
        let mut icmp = vec![kind, code, 0, 0, 0, 0, 0, 0];
        icmp.extend_from_slice(&[0x60, 0, 0, 0, 0, 8, 58, 64]);
        icmp.extend_from_slice(&Ipv6Addr::LOCALHOST.octets());
        icmp.extend_from_slice(&target.octets());
        icmp.extend_from_slice(&[128, 0, 0, 0, 0, 1, 0, 0]);
        icmp
    }

    #[test]
    fn only_an_echo_reply_counts() {
        let target: Ipv6Addr = "2001:db8::2".parse().unwrap();
        let router: Ipv6Addr = "2001:db8::1".parse().unwrap();

        let reply = Icmpv6Packet::decode(&icmpv6(ECHO_REPLY_V6, 0, target), target).unwrap();
        assert_eq!(not_echo_reply(&IcmpPacket::V6(reply)), None);

        // Destination unreachable, no route.
        let error = Icmpv6Packet::decode(&icmpv6(1, 0, target), router).unwrap();
        let reason = not_echo_reply(&IcmpPacket::V6(error)).unwrap();
        assert_eq!(reason, "ICMP type 1 code 0 from 2001:db8::1");
    }

    /// An IP address needs no lookup, so even a zero timeout cannot fail it.
    #[tokio::test]
    async fn an_ip_address_is_not_looked_up() {
        let ip = resolve("127.0.0.1", Duration::ZERO).await.unwrap();
        assert_eq!(ip, IpAddr::from([127, 0, 0, 1]));
    }

    #[test]
    fn mean_of_round_trips() {
        let rtts = [Duration::from_millis(2), Duration::from_millis(4)];
        assert_eq!(mean(&rtts), Some(Duration::from_millis(3)));
        assert_eq!(mean(&[]), None);
    }
}
