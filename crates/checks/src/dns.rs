//! The DNS check: a lookup of one name and record type, optionally against a
//! chosen resolver, whose answer must contain every expected value.

use std::{
    net::{IpAddr, SocketAddr},
    time::{Duration, Instant},
};

use hickory_resolver::{
    ResolverBuilder, TokioResolver,
    config::{ConnectionConfig, NameServerConfig, ResolveHosts, ResolverConfig, ResolverOpts},
    net::{NetError, runtime::TokioRuntimeProvider},
    proto::rr::RecordType as WireType,
    system_conf::read_system_conf,
};
use valycheck_core::{DnsCheck, Outcome, RecordType};

use crate::{down, quote, up, within};

/// Bounds the quoted answer: the server chooses how large it is.
const MAX_SHOWN: usize = 256;

type SystemConf = (ResolverConfig, ResolverOpts);

/// Read afresh each check so a changed `resolv.conf` (DHCP, VPN) is picked up;
/// it blocks, so [`resolver`] runs it on the blocking pool.
#[cfg_attr(
    all(unix, not(target_vendor = "apple"), not(target_os = "android")),
    expect(
        clippy::useless_conversion,
        reason = "hickory's unix read_system_conf already returns NetError; apple, android and windows return ProtoError"
    )
)]
fn system_conf() -> Result<SystemConf, NetError> {
    read_system_conf().map_err(Into::into)
}

pub(crate) async fn run(check: &DnsCheck, timeout: Duration) -> Outcome {
    let record = wire_type(check.record);
    let resolver = match resolver(check.resolver, timeout, system_conf).await {
        Ok(resolver) => resolver,
        Err(err) => return down(format!("cannot set up the DNS resolver: {err}")),
    };
    let start = Instant::now();
    let what = format!("{record} lookup of {}", check.name);
    let lookup =
        match within(timeout, Some(&what), resolver.lookup(check.name.as_str(), record)).await {
            Ok(lookup) => lookup,
            Err(outcome) => return outcome,
        };
    let latency = start.elapsed();
    // A lookup that followed a CNAME also returns it: keep only the type asked for.
    let answers: Vec<String> = lookup
        .answers()
        .iter()
        .filter(|answer| answer.record_type() == record)
        .map(|answer| answer.data.to_string())
        .collect();
    match failure(check, record, &answers) {
        None => up(latency),
        Some(reason) => down(reason),
    }
}

/// No cache and no hosts file, so every run asks the server.
async fn resolver(
    server: Option<SocketAddr>,
    timeout: Duration,
    system: fn() -> Result<SystemConf, NetError>,
) -> Result<TokioResolver, NetError> {
    let mut builder = match server {
        Some(addr) => {
            let connections = [ConnectionConfig::udp(), ConnectionConfig::tcp()]
                .into_iter()
                .map(|mut connection| {
                    connection.port = addr.port();
                    connection
                })
                .collect();
            let server = NameServerConfig::new(addr.ip(), true, connections);
            TokioResolver::builder_with_config(
                ResolverConfig::from_name_servers(vec![server]),
                TokioRuntimeProvider::default(),
            )
        }
        None => system_builder(system).await?,
    };
    let opts: &mut ResolverOpts = builder.options_mut();
    opts.timeout = timeout;
    opts.attempts = 1;
    opts.cache_size = 0;
    opts.use_hosts_file = ResolveHosts::Never;
    builder.build()
}

async fn system_builder(
    system: fn() -> Result<SystemConf, NetError>,
) -> Result<ResolverBuilder<TokioRuntimeProvider>, NetError> {
    let (config, options) = tokio::task::spawn_blocking(system).await.map_err(|err| {
        NetError::from(format!("reading the system resolver configuration failed: {err}"))
    })??;
    let mut builder = TokioResolver::builder_with_config(config, TokioRuntimeProvider::default());
    *builder.options_mut() = options;
    Ok(builder)
}

/// Values compare ignoring ASCII case and a trailing dot; addresses compare
/// as addresses (`2001:0db8::0001` matches `2001:db8::1`).
fn failure(check: &DnsCheck, record: WireType, answers: &[String]) -> Option<String> {
    let name = &check.name;
    if answers.is_empty() {
        return Some(format!("no {record} records for {name}"));
    }
    let missing: Vec<&str> = check
        .expected
        .iter()
        .filter(|expected| !answers.iter().any(|answer| same(answer, expected)))
        .map(String::as_str)
        .collect();
    (!missing.is_empty()).then(|| {
        let shown = quote::cut(&answers.join(", "), MAX_SHOWN);
        format!("{record} answer for {name} ({shown}) lacks {}", missing.join(", "))
    })
}

fn same(answer: &str, expected: &str) -> bool {
    let trim = |value: &str| value.trim().trim_end_matches('.').to_owned();
    let (answer, expected) = (trim(answer), trim(expected));
    match (answer.parse::<IpAddr>(), expected.parse::<IpAddr>()) {
        (Ok(answer), Ok(expected)) => answer == expected,
        _ => answer.eq_ignore_ascii_case(&expected),
    }
}

const fn wire_type(record: RecordType) -> WireType {
    match record {
        RecordType::A => WireType::A,
        RecordType::Aaaa => WireType::AAAA,
        RecordType::Cname => WireType::CNAME,
        RecordType::Mx => WireType::MX,
        RecordType::Ns => WireType::NS,
        RecordType::Txt => WireType::TXT,
        RecordType::Srv => WireType::SRV,
        RecordType::Caa => WireType::CAA,
        RecordType::Ptr => WireType::PTR,
        RecordType::Soa => WireType::SOA,
    }
}

#[cfg(test)]
mod tests {
    use std::{assert_matches, net::Ipv4Addr};

    use hickory_resolver::proto::{
        op::{Message, Metadata, ResponseCode},
        rr::{
            Name, RData, Record,
            rdata::{A, CNAME, MX, TXT},
        },
    };
    use tokio::net::UdpSocket;
    use valycheck_core::Verdict;

    use super::*;
    use crate::tests::reason;

    const SHORT: Duration = Duration::from_secs(2);

    fn zone(name: &str, record: WireType) -> Vec<RData> {
        let name_of = |text: &str| Name::from_ascii(text).unwrap();
        match (name, record) {
            ("www.example.test.", WireType::A) => vec![
                RData::A(A(Ipv4Addr::new(192, 0, 2, 1))),
                RData::A(A(Ipv4Addr::new(192, 0, 2, 2))),
            ],
            ("example.test.", WireType::MX) => {
                vec![RData::MX(MX::new(10, name_of("mail.example.test.")))]
            }
            ("example.test.", WireType::TXT) => {
                vec![RData::TXT(TXT::try_from("v=ok".to_owned()).unwrap())]
            }
            ("alias.example.test.", WireType::CNAME) => {
                vec![RData::CNAME(CNAME(name_of("www.example.test.")))]
            }
            _ => Vec::new(),
        }
    }

    async fn serve() -> SocketAddr {
        let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let addr = socket.local_addr().unwrap();
        tokio::spawn(async move {
            let mut buf = [0_u8; 512];
            loop {
                let (len, peer) = socket.recv_from(&mut buf).await.unwrap();
                let reply = answer(&Message::from_vec(&buf[..len]).unwrap());
                socket.send_to(&reply.to_vec().unwrap(), peer).await.unwrap();
            }
        });
        addr
    }

    fn answer(query: &Message) -> Message {
        let mut reply = Message::response(query.metadata.id, query.metadata.op_code);
        reply.metadata = Metadata::response_from_request(&query.metadata);
        let question = query.queries[0].clone();
        let data = zone(&question.name().to_ascii(), question.query_type());
        if data.is_empty() {
            reply.metadata.response_code = ResponseCode::NXDomain;
        }
        for rdata in data {
            reply.add_answer(Record::from_rdata(question.name().clone(), 60, rdata));
        }
        reply.add_query(question);
        reply
    }

    fn check(server: SocketAddr, name: &str, record: RecordType, expected: &[&str]) -> DnsCheck {
        DnsCheck {
            name: name.parse().unwrap(),
            record,
            resolver: Some(server),
            expected: expected.iter().map(|&value| value.to_owned()).collect(),
        }
    }

    #[tokio::test]
    async fn any_answer_is_up_without_expectations() {
        let server = serve().await;
        let outcome = run(&check(server, "www.example.test.", RecordType::A, &[]), SHORT).await;
        assert_eq!(outcome.verdict, Verdict::Up, "{outcome:?}");
        assert!(outcome.latency.is_some());
    }

    #[tokio::test]
    async fn expected_values_must_all_be_answered() {
        let server = serve().await;
        let both = ["192.0.2.2", "192.0.2.1"];
        let outcome = run(&check(server, "www.example.test.", RecordType::A, &both), SHORT).await;
        assert_eq!(outcome.verdict, Verdict::Up, "{outcome:?}");

        let wrong = ["192.0.2.1", "192.0.2.9"];
        let outcome = run(&check(server, "www.example.test.", RecordType::A, &wrong), SHORT).await;
        let reason = reason(&outcome);
        assert!(reason.contains("lacks 192.0.2.9"), "{reason}");
        assert!(!reason.contains("lacks 192.0.2.1"), "{reason}");
    }

    #[tokio::test]
    async fn names_compare_without_case_or_trailing_dot() {
        let server = serve().await;
        let mx = check(server, "example.test.", RecordType::Mx, &["10 MAIL.example.test"]);
        assert_eq!(run(&mx, SHORT).await.verdict, Verdict::Up);
        let txt = check(server, "example.test.", RecordType::Txt, &["v=ok"]);
        assert_eq!(run(&txt, SHORT).await.verdict, Verdict::Up);
        let cname = check(server, "alias.example.test.", RecordType::Cname, &["www.example.test"]);
        assert_eq!(run(&cname, SHORT).await.verdict, Verdict::Up);
    }

    #[tokio::test]
    async fn unknown_name_is_down() {
        let server = serve().await;
        let outcome = run(&check(server, "nope.example.test.", RecordType::A, &[]), SHORT).await;
        assert!(reason(&outcome).contains("nope.example.test"), "{outcome:?}");
    }

    /// `run` gives the resolver the same 300ms as its own timeout, so either
    /// deadline can report first; the assertion accepts both spellings.
    #[tokio::test]
    async fn silent_server_times_out() {
        let silent = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let server = silent.local_addr().unwrap();
        let dns = check(server, "www.example.test.", RecordType::A, &[]);
        let outcome = run(&dns, Duration::from_millis(300)).await;
        let reason = reason(&outcome);
        let expected = [
            "A lookup of www.example.test. timed out after 300ms",
            "A lookup of www.example.test. failed: request timed out",
        ];
        assert!(expected.contains(&reason), "{outcome:?}");
    }

    /// Not a `localhost` name, which the resolver answers itself (RFC 6761).
    fn hosts_file_name() -> Option<String> {
        let hosts = std::fs::read_to_string("/etc/hosts").ok()?;
        hosts.lines().find_map(|line| {
            let mut fields = line.split('#').next()?.split_whitespace();
            fields.next()?.parse::<Ipv4Addr>().ok()?;
            fields.find(|name| !name.contains("localhost")).map(|name| format!("{name}."))
        })
    }

    /// Skipped where the hosts file has no such name (as on CI).
    #[tokio::test]
    async fn hosts_file_does_not_answer_for_the_server() {
        let Some(name) = hosts_file_name() else {
            eprintln!("skipped: /etc/hosts maps no non-localhost name to an IPv4 address");
            return;
        };
        let silent = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let server = silent.local_addr().unwrap();
        let dns = check(server, &name, RecordType::A, &[]);
        let outcome = run(&dns, Duration::from_millis(300)).await;
        assert_matches!(outcome.verdict, Verdict::Down { .. }, "{name}");
    }

    #[tokio::test]
    async fn the_resolver_never_reads_the_hosts_file() {
        let chosen = resolver(Some("127.0.0.1:53".parse().unwrap()), SHORT, system_conf);
        let chosen = chosen.await.unwrap();
        assert_eq!(chosen.options().use_hosts_file, ResolveHosts::Never);
        assert_eq!(chosen.options().cache_size, 0);
        let system = resolver(None, SHORT, fixture_conf).await.unwrap();
        assert_eq!(system.options().use_hosts_file, ResolveHosts::Never);
        assert_eq!(system.options().cache_size, 0);
    }

    #[test]
    fn addresses_compare_as_addresses() {
        assert!(same("2001:db8::1", "2001:0db8:0:0:0:0:0:1"));
        assert!(same("2001:db8::1", "2001:DB8::1"));
        assert!(!same("2001:db8::1", "2001:db8::2"));
        assert!(!same("192.0.2.1", "192.0.2.10"));
    }

    #[test]
    fn an_empty_answer_fails() {
        let dns = check("127.0.0.1:53".parse().unwrap(), "x.test.", RecordType::A, &[]);
        let reason = failure(&dns, WireType::A, &[]).unwrap();
        assert_eq!(reason, "no A records for x.test.");
    }

    #[test]
    fn a_large_answer_set_is_cut_in_the_reason() {
        let dns = check("127.0.0.1:53".parse().unwrap(), "big.test.", RecordType::Txt, &["wanted"]);
        let answers: Vec<String> =
            (0..1000).map(|i| format!("record {i} {}", "é".repeat(50))).collect();
        let reason = failure(&dns, WireType::TXT, &answers).unwrap();
        let frame = "TXT answer for big.test. (…) lacks wanted";
        assert!(
            reason.len() <= MAX_SHOWN.saturating_add(frame.len()),
            "{} bytes: {reason}",
            reason.len()
        );
        assert!(reason.starts_with("TXT answer for big.test. (record 0 é"), "{reason}");
        assert!(reason.ends_with("…) lacks wanted"), "{reason}");
    }

    #[test]
    fn a_small_answer_set_is_quoted_whole() {
        let dns = check("127.0.0.1:53".parse().unwrap(), "x.test.", RecordType::Txt, &["wanted"]);
        let reason = failure(&dns, WireType::TXT, &["a".to_owned(), "b".to_owned()]).unwrap();
        assert_eq!(reason, "TXT answer for x.test. (a, b) lacks wanted");
        let exact = "x".repeat(MAX_SHOWN);
        let reason = failure(&dns, WireType::TXT, std::slice::from_ref(&exact)).unwrap();
        assert_eq!(reason, format!("TXT answer for x.test. ({exact}) lacks wanted"));
    }

    #[expect(
        clippy::unnecessary_wraps,
        reason = "it stands in for system_conf, so it has the reader's signature"
    )]
    fn fixture_conf() -> Result<SystemConf, NetError> {
        let server = NameServerConfig::udp_and_tcp(Ipv4Addr::LOCALHOST.into());
        Ok((ResolverConfig::from_name_servers(vec![server]), ResolverOpts::default()))
    }

    fn unreadable_conf() -> Result<SystemConf, NetError> {
        Err(NetError::from("no /etc/resolv.conf"))
    }

    #[tokio::test]
    async fn a_failed_system_read_is_retried_by_the_next_check() {
        let failed = resolver(None, SHORT, unreadable_conf).await.err().map(|e| e.to_string());
        assert_eq!(failed.as_deref(), Some("no /etc/resolv.conf"));
        let read = resolver(None, SHORT, fixture_conf).await.unwrap();
        assert_eq!(read.options().cache_size, 0);
    }
}
