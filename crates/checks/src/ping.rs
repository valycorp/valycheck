//! The ping check: ICMP echo requests to a host, up when any is answered.
//!
//! The socket is an unprivileged ICMP datagram socket where the kernel allows
//! one (Linux: the process's group is in `net.ipv4.ping_group_range`), and a
//! raw socket otherwise, which needs `CAP_NET_RAW`. When neither opens the
//! outcome is down and says how to allow one.

use std::{
    fmt, io,
    net::{IpAddr, SocketAddr},
    num::NonZero,
    sync::atomic::{AtomicU16, Ordering},
    time::Duration,
};

use surge_ping::{Client, Config, ICMP, IcmpPacket, PingIdentifier, PingSequence, Pinger};
use tokio::{
    net::lookup_host,
    time::{self, Instant},
};
use valycheck_core::{Outcome, PingCheck};

use crate::{down, up};

/// The ICMP type of an echo reply, for IPv4 and for IPv6.
const ECHO_REPLY_V4: u8 = 0;
const ECHO_REPLY_V6: u8 = 129;

/// The echo payload; its content does not matter.
const PAYLOAD: [u8; 16] = [0; 16];

/// The least time one echo request waits for its reply, however many are
/// left to send, unless less than that is left of the run.
const MIN_ECHO_WAIT: Duration = Duration::from_secs(1);

/// Tells concurrent pings apart on raw sockets, which see every echo reply.
static NEXT_IDENT: AtomicU16 = AtomicU16::new(1);

/// Why the host has no address to ping; its `Display` is the reason the
/// check is down.
#[derive(Debug)]
enum ResolveError {
    TimedOut { host: String, timeout: Duration },
    Lookup { host: String, source: io::Error },
    NoAddress(String),
}

impl fmt::Display for ResolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TimedOut { host, timeout } => {
                write!(f, "lookup of {host} timed out after {timeout:?}")
            }
            Self::Lookup { host, source } => write!(f, "cannot resolve {host}: {source}"),
            Self::NoAddress(host) => write!(f, "{host} resolves to no address"),
        }
    }
}

impl std::error::Error for ResolveError {}

/// What the echo requests of one run came to.
struct Echoes {
    /// The round-trip times of the answered requests.
    rtts: Vec<Duration>,
    /// Why the last unanswered request failed.
    last_error: Option<String>,
    /// How many requests were sent before the run's deadline.
    sent: u8,
}

/// Resolves the host, then sends `check.count` echo requests one after the
/// other. Up when at least one is answered, with the mean round-trip time as
/// latency.
///
/// The whole run, lookup included, has one deadline, `timeout` from its
/// start: each request waits for its reply at most an equal share of the
/// time left (at least [`MIN_ECHO_WAIT`] while that much is left), and none
/// is sent once the deadline has passed. A run therefore takes at most
/// `timeout` plus the time to open the socket, whatever its count.
pub(crate) async fn run(check: &PingCheck, timeout: Duration) -> Outcome {
    let deadline = Instant::now().checked_add(timeout);
    let ip = match resolve(check.host.as_str(), timeout).await {
        Ok(ip) => ip,
        Err(err) => return down(err.to_string()),
    };
    let client = match Client::new(&config(ip)) {
        Ok(client) => client,
        Err(err) => return down(socket_error(&err)),
    };
    let ident = PingIdentifier(NEXT_IDENT.fetch_add(1, Ordering::Relaxed));
    let mut pinger = client.pinger(ip, ident).await;
    let echoes = echoes(&mut pinger, check.count, || {
        deadline.map_or(timeout, |deadline| deadline.saturating_duration_since(Instant::now()))
    })
    .await;
    match mean(&echoes.rtts) {
        Some(latency) => up(latency),
        None => down(no_reply(ip, check.count, timeout, &echoes)),
    }
}

/// Sends up to `count` echo requests with `pinger`, one after the other,
/// while `left` says time is left of the run.
async fn echoes(pinger: &mut Pinger, count: NonZero<u8>, left: impl Fn() -> Duration) -> Echoes {
    let mut echoes = Echoes { rtts: Vec::new(), last_error: None, sent: 0 };
    for seq in 0..count.get() {
        let left = left();
        if left.is_zero() {
            break;
        }
        pinger.timeout(echo_wait(left, count.get().saturating_sub(seq)));
        echoes.sent = seq.saturating_add(1);
        match pinger.ping(PingSequence(u16::from(seq)), &PAYLOAD).await {
            Ok((reply, rtt)) => match not_echo_reply(&reply) {
                None => echoes.rtts.push(rtt),
                Some(reason) => echoes.last_error = Some(reason),
            },
            Err(err) => echoes.last_error = Some(err.to_string()),
        }
    }
    echoes
}

/// How long the next echo request waits for its reply: an equal share of
/// the time `left` among the `pending` requests still to send, at least
/// [`MIN_ECHO_WAIT`] but never more than is left.
fn echo_wait(left: Duration, pending: u8) -> Duration {
    left.checked_div(u32::from(pending)).unwrap_or(left).max(MIN_ECHO_WAIT).min(left)
}

/// The reason for a run in which no echo request to `ip` was answered,
/// saying when the deadline cut it short.
fn no_reply(ip: IpAddr, count: NonZero<u8>, timeout: Duration, echoes: &Echoes) -> String {
    let err = echoes.last_error.as_deref().unwrap_or("no error reported");
    if echoes.sent < count.get() {
        format!(
            "no reply from {ip} within {timeout:?}: the deadline passed after {} of {count} \
             echo request(s): {err}",
            echoes.sent
        )
    } else {
        format!("no reply from {ip} to {count} echo request(s): {err}")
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
async fn resolve(host: &str, timeout: Duration) -> Result<IpAddr, ResolveError> {
    resolve_with(host, timeout, lookup_host((host, 0))).await
}

/// [`resolve`] with the name lookup passed in, so a test can stand in a
/// lookup whose answer and timing it controls. `lookup` is not polled when `host` is an
/// IP address.
async fn resolve_with<A>(
    host: &str,
    timeout: Duration,
    lookup: impl Future<Output = io::Result<A>>,
) -> Result<IpAddr, ResolveError>
where
    A: Iterator<Item = SocketAddr>,
{
    if let Ok(ip) = host.parse() {
        return Ok(ip);
    }
    let mut addrs = time::timeout(timeout, lookup)
        .await
        .map_err(|_elapsed| ResolveError::TimedOut { host: host.to_owned(), timeout })?
        .map_err(|source| ResolveError::Lookup { host: host.to_owned(), source })?;
    addrs.next().map(|addr| addr.ip()).ok_or_else(|| ResolveError::NoAddress(host.to_owned()))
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
    use std::net::Ipv6Addr;

    use surge_ping::Icmpv6Packet;

    use valycheck_core::Verdict;

    use super::*;
    use crate::tests::reason;

    /// Pings the loopback address. Where the runner may open neither kind of
    /// ICMP socket, the test is skipped at run time, saying so, rather than
    /// failed: that is the environment, not the check. CI included: its
    /// GitHub-hosted runners refuse unprivileged ICMP sockets, and the shared
    /// workflow allows no setup step to change that. The down paths that need
    /// no socket are covered by tests that always run.
    #[tokio::test]
    async fn loopback_answers() {
        let check =
            PingCheck { host: "127.0.0.1".parse().unwrap(), count: NonZero::<u8>::new(2).unwrap() };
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

    /// A name that never resolves (RFC 6761). The tests hand
    /// [`resolve_with`] the lookup's answer, so none asks the system's
    /// resolver.
    const UNRESOLVABLE: &str = "valycheck-test.invalid";

    #[tokio::test]
    async fn a_failed_lookup_is_down() {
        let failed = io::Error::other("no such host");
        let lookup = std::future::ready(Err::<std::vec::IntoIter<SocketAddr>, _>(failed));
        let err = resolve_with(UNRESOLVABLE, Duration::from_secs(10), lookup).await.unwrap_err();
        let outcome = down(err.to_string());
        assert_eq!(reason(&outcome), format!("cannot resolve {UNRESOLVABLE}: no such host"));
    }

    #[tokio::test]
    async fn a_lookup_with_no_address_is_down() {
        let lookup = std::future::ready(Ok(Vec::<SocketAddr>::new().into_iter()));
        let err = resolve_with(UNRESOLVABLE, Duration::from_secs(10), lookup).await.unwrap_err();
        let outcome = down(err.to_string());
        assert_eq!(reason(&outcome), format!("{UNRESOLVABLE} resolves to no address"));
    }

    /// The lookup never completes, so only the deadline can end it: a real
    /// lookup could answer before a zero timeout fires and race the test.
    #[tokio::test]
    async fn a_lookup_past_the_deadline_is_down() {
        let lookup = std::future::pending::<io::Result<std::vec::IntoIter<SocketAddr>>>();
        let err = resolve_with(UNRESOLVABLE, Duration::ZERO, lookup).await.unwrap_err();
        let outcome = down(err.to_string());
        assert_eq!(reason(&outcome), format!("lookup of {UNRESOLVABLE} timed out after 0ns"));
        assert_eq!(outcome.latency, None);
    }

    /// An IP address needs no lookup, so even a zero timeout cannot fail it.
    #[tokio::test]
    async fn an_ip_address_is_not_looked_up() {
        let ip = resolve("127.0.0.1", Duration::ZERO).await.unwrap();
        assert_eq!(ip, IpAddr::from([127, 0, 0, 1]));
    }

    #[test]
    fn echo_requests_share_the_time_left() {
        let secs = Duration::from_secs;
        assert_eq!(echo_wait(secs(9), 3), secs(3));
        assert_eq!(echo_wait(secs(10), 255), MIN_ECHO_WAIT, "at least the minimum");
        let little = Duration::from_millis(300);
        assert_eq!(echo_wait(little, 3), little, "never more than is left");
        assert_eq!(echo_wait(Duration::ZERO, 1), Duration::ZERO);
    }

    #[test]
    fn a_run_cut_short_says_so() {
        let ip = IpAddr::from([192, 0, 2, 1]);
        let count = NonZero::<u8>::new(5).unwrap();
        let timeout = Duration::from_secs(10);
        let lost = |sent| Echoes { rtts: Vec::new(), last_error: Some("Timeout".into()), sent };
        assert_eq!(
            no_reply(ip, count, timeout, &lost(2)),
            "no reply from 192.0.2.1 within 10s: the deadline passed after 2 of 5 echo \
             request(s): Timeout"
        );
        assert_eq!(
            no_reply(ip, count, timeout, &lost(5)),
            "no reply from 192.0.2.1 to 5 echo request(s): Timeout"
        );
    }

    #[test]
    fn mean_of_round_trips() {
        let rtts = [Duration::from_millis(2), Duration::from_millis(4)];
        assert_eq!(mean(&rtts), Some(Duration::from_millis(3)));
        assert_eq!(mean(&[]), None);
    }
}
