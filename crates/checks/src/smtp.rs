//! The SMTP check: a server that greets with `220` and accepts `EHLO`, over
//! TLS when the check asks for it, all within the check's timeout.
//!
//! It speaks just enough SMTP for that (`EHLO`, `STARTTLS`, `QUIT`), so it
//! needs no client library. Over TLS the certificate is verified as reqwest
//! verifies it (the platform verifier, on ring) unless the check says
//! `certificate = "insecure"`, and its expiry is recorded either way.

use std::{
    fmt, io,
    net::{IpAddr, SocketAddr},
    time::Instant,
};

use jiff::Timestamp;
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    net::TcpStream,
};
use valycheck_core::{Outcome, SmtpCheck, SmtpTls, Verdict, cert_expires_after};

use crate::{
    Certificate,
    endpoint::Stream,
    quote,
    tls::{self, Alpn},
    within,
};

/// The `EHLO` command for a connection from `local`. The client has no
/// domain name of its own, so it gives its address as a literal, as RFC 5321
/// asks; servers may reject a bare `localhost`.
fn ehlo_command(local: io::Result<SocketAddr>) -> String {
    match local.map(|addr| addr.ip().to_canonical()) {
        Ok(IpAddr::V4(ip)) => format!("EHLO [{ip}]"),
        Ok(IpAddr::V6(ip)) => format!("EHLO [IPv6:{ip}]"),
        Err(_) => "EHLO localhost".to_owned(),
    }
}

/// The longest reply line read; a longer one is cut there. SMTP allows 512.
const MAX_LINE: u64 = 1024;

/// The most lines one reply may have.
const MAX_LINES: usize = 100;

/// Why the check is down; its `Display` is the reason. `what` names the
/// reply concerned, such as `greeting` or `EHLO reply`.
#[derive(Debug)]
enum Error {
    Connect {
        addr: String,
        source: io::Error,
    },
    Tls(tls::Error),
    NoStarttls,
    /// The server spoke before it was spoken to, after its `after`.
    Buffered {
        after: &'static str,
    },
    Send {
        name: String,
        source: io::Error,
    },
    Unexpected {
        what: String,
        reply: Reply,
    },
    TooLong {
        what: String,
    },
    Read {
        what: String,
        source: io::Error,
    },
    Closed {
        what: String,
    },
    Incomplete {
        what: String,
        partial: String,
    },
    Malformed {
        what: String,
        line: String,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Connect { addr, source } => write!(f, "connecting to {addr} failed: {source}"),
            Self::Tls(err) => write!(f, "{err}"),
            Self::NoStarttls => f.write_str("the server does not offer STARTTLS"),
            Self::Buffered { after } => write!(f, "the server sent data after its {after}"),
            Self::Send { name, source } => write!(f, "sending {name} failed: {source}"),
            Self::Unexpected { what, reply } => write!(f, "unexpected {what} `{reply}`"),
            Self::TooLong { what } => write!(f, "the {what} is longer than {MAX_LINES} lines"),
            Self::Read { what, source } => write!(f, "reading the {what} failed: {source}"),
            Self::Closed { what } => {
                write!(f, "the server closed the connection before its {what}")
            }
            Self::Incomplete { what, partial } => write!(f, "incomplete {what} `{partial}`"),
            Self::Malformed { what, line } => write!(f, "malformed {what} `{line}`"),
        }
    }
}

impl std::error::Error for Error {}

/// Talks to the check's server and judges what it found.
pub(crate) async fn run(check: &SmtpCheck) -> Outcome {
    let start = Instant::now();
    let mut certificate = Certificate::default();
    let session = session(check, &mut certificate);
    match within(check.timeout.as_duration(), None, session).await {
        Ok(()) => judge(check, start, certificate.expires_at, Timestamp::now()),
        Err(outcome) => certificate.reported_by(outcome),
    }
}

/// The outcome of a conversation that went through: up unless the check's
/// `min_cert_days` is not met, measured from `now`.
fn judge(
    check: &SmtpCheck,
    start: Instant,
    cert_expires_at: Option<Timestamp>,
    now: Timestamp,
) -> Outcome {
    let verdict = match check
        .security
        .min_cert_days()
        .map(|days| cert_expires_after(cert_expires_at, days, now))
    {
        Some(Err(reason)) => Verdict::Down { reason: reason.to_string() },
        None | Some(Ok(())) => Verdict::Up,
    };
    Outcome { verdict, latency: Some(start.elapsed()), cert_expires_at }
}

/// The whole conversation, recording the certificate's expiry in
/// `certificate` over TLS. The error is the reason the check is down.
async fn session(check: &SmtpCheck, certificate: &mut Certificate) -> Result<(), Error> {
    let (host, port) = (check.host.as_str(), check.port());
    let tcp = TcpStream::connect((host, port))
        .await
        .map_err(|source| Error::Connect { addr: quote::address(host, port), source })?;
    let ehlo = ehlo_command(tcp.local_addr());
    let policy = check.security.certificate();
    match check.security.tls() {
        mode @ (SmtpTls::None | SmtpTls::Tls) => {
            let stream = if mode == SmtpTls::Tls {
                let tls = tls::connect(tcp, check.host.as_str(), policy, Alpn::None, certificate)
                    .await
                    .map_err(Error::Tls)?;
                Stream::Tls(Box::new(tls))
            } else {
                Stream::Plain(tcp)
            };
            let mut conn = BufReader::new(stream);
            hello(&mut conn, &ehlo).await?;
            quit(&mut conn).await;
            Ok(())
        }
        SmtpTls::Starttls => {
            let mut conn = BufReader::new(tcp);
            let reply = hello(&mut conn, &ehlo).await?;
            if !reply.offers("STARTTLS") {
                return Err(Error::NoStarttls);
            }
            command(&mut conn, "STARTTLS", 220).await?;
            // Anything already sent would be read as if it came over TLS.
            nothing_buffered(&conn, "STARTTLS reply")?;
            let tls = tls::connect(
                conn.into_inner(),
                check.host.as_str(),
                policy,
                Alpn::None,
                certificate,
            )
            .await
            .map_err(Error::Tls)?;
            let mut conn = BufReader::new(tls);
            command(&mut conn, &ehlo, 250).await?;
            quit(&mut conn).await;
            Ok(())
        }
    }
}

/// Reads the greeting, which must be `220`, and says `EHLO`; yields the
/// `EHLO` reply.
async fn hello<S: AsyncRead + AsyncWrite + Unpin>(
    conn: &mut BufReader<S>,
    ehlo: &str,
) -> Result<Reply, Error> {
    expect(read_reply(conn, "greeting").await?, 220, "greeting")?;
    // A reply already sent would be read as the answer to `EHLO`.
    nothing_buffered(conn, "greeting")?;
    command(conn, ehlo, 250).await
}

/// Fails when the server sent more than the reply read last, `after`: a
/// server may not speak before it is spoken to.
fn nothing_buffered<S: AsyncRead>(conn: &BufReader<S>, after: &'static str) -> Result<(), Error> {
    if conn.buffer().is_empty() { Ok(()) } else { Err(Error::Buffered { after }) }
}

/// Says `QUIT` without waiting for the reply: the server has already
/// answered all the check asks of it, so a server slow to answer `QUIT` must
/// not turn a passed check into a timeout.
async fn quit<S: AsyncRead + AsyncWrite + Unpin>(conn: &mut BufReader<S>) {
    let _ = send(conn, "QUIT").await;
}

/// Sends `line` and reads the reply, whose code must be `want`.
async fn command<S: AsyncRead + AsyncWrite + Unpin>(
    conn: &mut BufReader<S>,
    line: &str,
    want: u16,
) -> Result<Reply, Error> {
    let name = line.split(' ').next().unwrap_or(line);
    send(conn, line).await?;
    let what = format!("{name} reply");
    expect(read_reply(conn, &what).await?, want, &what)
}

async fn send<S: AsyncRead + AsyncWrite + Unpin>(
    conn: &mut BufReader<S>,
    line: &str,
) -> Result<(), Error> {
    let name = line.split(' ').next().unwrap_or(line);
    let stream = conn.get_mut();
    let sent = async {
        stream.write_all(format!("{line}\r\n").as_bytes()).await?;
        stream.flush().await
    };
    sent.await.map_err(|source| Error::Send { name: name.to_owned(), source })
}

/// `reply` when its code is `want`.
fn expect(reply: Reply, want: u16, what: &str) -> Result<Reply, Error> {
    if reply.code == want {
        Ok(reply)
    } else {
        Err(Error::Unexpected { what: what.to_owned(), reply })
    }
}

/// A server reply: its code and the text of each of its lines.
#[derive(Debug, PartialEq, Eq)]
struct Reply {
    code: u16,
    lines: Vec<String>,
}

impl Reply {
    /// Whether an `EHLO` reply lists `extension`. Its first line is the
    /// server's name, not an extension.
    fn offers(&self, extension: &str) -> bool {
        self.lines.iter().skip(1).any(|line| {
            line.split_whitespace().next().is_some_and(|word| word.eq_ignore_ascii_case(extension))
        })
    }
}

impl fmt::Display for Reply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.lines.first().map(String::as_str) {
            None | Some("") => write!(f, "{}", self.code),
            Some(text) => write!(f, "{} {text}", self.code),
        }
    }
}

/// Reads one reply, all its lines (`250-...` continues, `250 ...` ends);
/// `what` names it in errors.
async fn read_reply<S: AsyncRead + Unpin>(
    conn: &mut BufReader<S>,
    what: &str,
) -> Result<Reply, Error> {
    let mut code = None;
    let mut lines = Vec::new();
    loop {
        if lines.len() >= MAX_LINES {
            return Err(Error::TooLong { what: what.to_owned() });
        }
        let mut raw = Vec::new();
        (&mut *conn)
            .take(MAX_LINE)
            .read_until(b'\n', &mut raw)
            .await
            .map_err(|source| Error::Read { what: what.to_owned(), source })?;
        if raw.is_empty() {
            return Err(Error::Closed { what: what.to_owned() });
        }
        let Some(line) = raw.strip_suffix(b"\n") else {
            let partial = String::from_utf8_lossy(&raw).trim_end().to_owned();
            return Err(Error::Incomplete { what: what.to_owned(), partial });
        };
        let line = String::from_utf8_lossy(line.strip_suffix(b"\r").unwrap_or(line));
        let malformed = || Error::Malformed { what: what.to_owned(), line: line.to_string() };
        let (this, more, text) = parse_line(&line).ok_or_else(malformed)?;
        if *code.get_or_insert(this) != this {
            return Err(malformed());
        }
        lines.push(text.to_owned());
        if !more {
            return Ok(Reply { code: this, lines });
        }
    }
}

/// A reply line's code, whether more lines follow, and its text.
fn parse_line(line: &str) -> Option<(u16, bool, &str)> {
    let digits = line.get(..3).filter(|d| d.bytes().all(|b| b.is_ascii_digit()))?;
    let code = digits.parse().ok()?;
    match line.as_bytes().get(3) {
        Some(b'-') => Some((code, true, line.get(4..)?)),
        Some(b' ') => Some((code, false, line.get(4..)?)),
        None => Some((code, false, "")),
        Some(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use tokio::{net::TcpListener, task::JoinHandle};
    use valycheck_core::{SmtpSecurity, TlsPolicy};

    use super::*;
    use crate::{
        tests::reason,
        tls::tests::{acceptor, fixture_expiry},
    };

    /// How the fixture server answers.
    #[derive(Clone, Copy)]
    struct Fixture {
        /// Sent on connecting (after the handshake, with implicit TLS).
        greeting: &'static str,
        /// The reply to `EHLO`; with STARTTLS offered, the fixture adds it.
        ehlo: &'static str,
        /// Whether `EHLO` offers STARTTLS before TLS.
        offer_starttls: bool,
        /// The reply to `STARTTLS`; a `220` starts the handshake.
        starttls: &'static str,
        /// Whether the connection is TLS from the start.
        implicit_tls: bool,
        /// Whether `QUIT` is answered; when not, the connection hangs.
        answer_quit: bool,
    }

    const EHLO: &str = "250-fixture.test\r\n250 8BITMIME\r\n";
    const EHLO_STARTTLS: &str = "250-fixture.test\r\n250-STARTTLS\r\n250 8BITMIME\r\n";

    const PLAIN: Fixture = Fixture {
        greeting: "220 fixture.test ESMTP\r\n",
        ehlo: EHLO,
        offer_starttls: false,
        starttls: "502 no\r\n",
        implicit_tls: false,
        answer_quit: true,
    };
    const STARTTLS: Fixture =
        Fixture { offer_starttls: true, starttls: "220 go ahead\r\n", ..PLAIN };
    const IMPLICIT: Fixture = Fixture { implicit_tls: true, ..PLAIN };

    /// Serves one connection as `fixture` says; the handle yields the
    /// command lines it received.
    async fn serve(fixture: Fixture) -> (u16, JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut seen = Vec::new();
            if fixture.implicit_tls {
                if let Ok(tls) = acceptor().accept(tcp).await {
                    converse(tls, fixture, Phase::Implicit, &mut seen).await;
                }
            } else if let Some(tcp) = converse(tcp, fixture, Phase::Plain, &mut seen).await
                && let Ok(tls) = acceptor().accept(tcp).await
            {
                converse(tls, fixture, Phase::Upgraded, &mut seen).await;
            }
            seen
        });
        (port, handle)
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Phase {
        Plain,
        Upgraded,
        Implicit,
    }

    /// Talks SMTP on `stream` until `QUIT` or the client leaves, logging
    /// each command in `seen`; yields the stream when the client starts TLS.
    async fn converse<S: AsyncRead + AsyncWrite + Unpin>(
        stream: S,
        fixture: Fixture,
        phase: Phase,
        seen: &mut Vec<String>,
    ) -> Option<S> {
        let mut conn = BufReader::new(stream);
        if phase != Phase::Upgraded {
            conn.get_mut().write_all(fixture.greeting.as_bytes()).await.ok()?;
        }
        loop {
            let mut line = String::new();
            if conn.read_line(&mut line).await.ok()? == 0 {
                return None;
            }
            let line = line.trim_end().to_owned();
            let verb = line.split(' ').next().unwrap_or_default().to_ascii_uppercase();
            seen.push(line);
            let reply = match verb.as_str() {
                "EHLO" if phase == Phase::Plain && fixture.offer_starttls => EHLO_STARTTLS,
                "EHLO" => fixture.ehlo,
                "STARTTLS" if phase == Phase::Plain => {
                    conn.get_mut().write_all(fixture.starttls.as_bytes()).await.ok()?;
                    if fixture.starttls.starts_with("220") {
                        return Some(conn.into_inner());
                    }
                    continue;
                }
                "QUIT" if !fixture.answer_quit => std::future::pending().await,
                "QUIT" => {
                    conn.get_mut().write_all(b"221 bye\r\n").await.ok()?;
                    return None;
                }
                _ => "502 unknown command\r\n",
            };
            conn.get_mut().write_all(reply.as_bytes()).await.ok()?;
        }
    }

    fn check(port: u16, tls: SmtpTls) -> SmtpCheck {
        SmtpCheck {
            host: "127.0.0.1".parse().unwrap(),
            port: Some(port),
            security: security(tls, TlsPolicy::Insecure, None),
            timeout: "2s".parse().unwrap(),
        }
    }

    fn security(tls: SmtpTls, certificate: TlsPolicy, min_cert_days: Option<u16>) -> SmtpSecurity {
        SmtpSecurity::new(tls, certificate, min_cert_days).unwrap()
    }

    #[test]
    fn ehlo_gives_the_local_address_as_a_literal() {
        let v4: SocketAddr = "192.0.2.7:4000".parse().unwrap();
        assert_eq!(ehlo_command(Ok(v4)), "EHLO [192.0.2.7]");
        let v6: SocketAddr = "[2001:db8::1]:4000".parse().unwrap();
        assert_eq!(ehlo_command(Ok(v6)), "EHLO [IPv6:2001:db8::1]");
        let mapped: SocketAddr = "[::ffff:192.0.2.7]:4000".parse().unwrap();
        assert_eq!(ehlo_command(Ok(mapped)), "EHLO [192.0.2.7]");
        assert_eq!(ehlo_command(Err(io::ErrorKind::Other.into())), "EHLO localhost");
    }

    #[tokio::test]
    async fn a_plain_greeting_and_ehlo_is_up() {
        let (port, seen) = serve(PLAIN).await;
        let outcome = run(&check(port, SmtpTls::None)).await;
        assert_eq!(outcome.verdict, Verdict::Up, "{outcome:?}");
        assert!(outcome.latency.is_some());
        assert_eq!(outcome.cert_expires_at, None);
        assert_eq!(seen.await.unwrap(), ["EHLO [127.0.0.1]", "QUIT"]);
    }

    #[tokio::test]
    async fn an_unanswered_quit_does_not_matter() {
        let (port, _) = serve(Fixture { answer_quit: false, ..IMPLICIT }).await;
        let quick = SmtpCheck { timeout: "1s".parse().unwrap(), ..check(port, SmtpTls::Tls) };
        let outcome = run(&quick).await;
        assert_eq!(outcome.verdict, Verdict::Up, "{outcome:?}");
        assert_eq!(outcome.cert_expires_at, Some(fixture_expiry()));
    }

    #[tokio::test]
    async fn a_multi_line_greeting_is_one_reply() {
        let (port, _) =
            serve(Fixture { greeting: "220-fixture.test ESMTP\r\n220 welcome\r\n", ..PLAIN }).await;
        assert_eq!(run(&check(port, SmtpTls::None)).await.verdict, Verdict::Up);
    }

    /// A greeting of `lines` lines, leaked to fit [`Fixture::greeting`].
    fn greeting_of(lines: usize) -> &'static str {
        let mut greeting = "220-fixture.test\r\n".repeat(lines.saturating_sub(1));
        greeting.push_str("220 welcome\r\n");
        greeting.leak()
    }

    #[tokio::test]
    async fn a_greeting_over_the_line_limit_is_down() {
        let (port, _) = serve(Fixture { greeting: greeting_of(MAX_LINES), ..PLAIN }).await;
        let outcome = run(&check(port, SmtpTls::None)).await;
        assert_eq!(outcome.verdict, Verdict::Up, "{outcome:?}");

        let over = MAX_LINES.saturating_add(1);
        let (port, _) = serve(Fixture { greeting: greeting_of(over), ..PLAIN }).await;
        let outcome = run(&check(port, SmtpTls::None)).await;
        assert_eq!(reason(&outcome), "the greeting is longer than 100 lines");
    }

    #[tokio::test]
    async fn a_server_resetting_the_connection_after_ehlo_is_down() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            tcp.set_zero_linger().unwrap();
            let mut conn = BufReader::new(tcp);
            conn.get_mut().write_all(PLAIN.greeting.as_bytes()).await.unwrap();
            conn.read_line(&mut String::new()).await.unwrap();
        });
        let outcome = run(&check(port, SmtpTls::None)).await;
        let reason = reason(&outcome);
        assert!(reason.starts_with("reading the EHLO reply failed: "), "{reason}");
    }

    #[tokio::test]
    async fn starttls_upgrades_and_records_the_certificate() {
        let (port, seen) = serve(STARTTLS).await;
        let outcome = run(&check(port, SmtpTls::Starttls)).await;
        assert_eq!(outcome.verdict, Verdict::Up, "{outcome:?}");
        assert_eq!(outcome.cert_expires_at, Some(fixture_expiry()));
        assert_eq!(
            seen.await.unwrap(),
            ["EHLO [127.0.0.1]", "STARTTLS", "EHLO [127.0.0.1]", "QUIT"]
        );
    }

    #[tokio::test]
    async fn implicit_tls_records_the_certificate() {
        let (port, seen) = serve(IMPLICIT).await;
        let outcome = run(&check(port, SmtpTls::Tls)).await;
        assert_eq!(outcome.verdict, Verdict::Up, "{outcome:?}");
        assert_eq!(outcome.cert_expires_at, Some(fixture_expiry()));
        assert_eq!(seen.await.unwrap(), ["EHLO [127.0.0.1]", "QUIT"]);
    }

    /// The expiry is the connection's, so a conversation that fails after
    /// the handshake still reports it.
    #[tokio::test]
    async fn implicit_tls_keeps_the_certificate_expiry_when_ehlo_is_refused() {
        let (port, _) = serve(Fixture { ehlo: "550 go away\r\n", ..IMPLICIT }).await;
        let outcome = run(&check(port, SmtpTls::Tls)).await;
        assert_eq!(reason(&outcome), "unexpected EHLO reply `550 go away`");
        assert_eq!(outcome.cert_expires_at, Some(fixture_expiry()));
    }

    #[tokio::test]
    async fn min_cert_days_fails_a_certificate_expiring_sooner() {
        let (port, _) = serve(STARTTLS).await;
        let outcome = run(&SmtpCheck {
            security: security(SmtpTls::Starttls, TlsPolicy::Insecure, Some(40_000)),
            ..check(port, SmtpTls::Starttls)
        })
        .await;
        assert_eq!(
            reason(&outcome),
            "certificate expires at 2100-01-02T00:00:00Z, less than 40000 days away"
        );
        assert_eq!(
            outcome.cert_expires_at,
            Some(fixture_expiry()),
            "a failed check keeps the expiry"
        );
        assert!(outcome.latency.is_some());
    }

    #[test]
    fn min_cert_days_measures_from_now() {
        let check = SmtpCheck {
            security: security(SmtpTls::Tls, TlsPolicy::Insecure, Some(14)),
            ..check(25, SmtpTls::Tls)
        };
        let now: Timestamp = "2099-12-20T00:00:00Z".parse().unwrap();
        let outcome = judge(&check, Instant::now(), Some(fixture_expiry()), now);
        assert!(reason(&outcome).ends_with("less than 14 days away"), "{outcome:?}");
        let earlier: Timestamp = "2099-12-01T00:00:00Z".parse().unwrap();
        assert_eq!(
            judge(&check, Instant::now(), Some(fixture_expiry()), earlier).verdict,
            Verdict::Up
        );
        assert_eq!(reason(&judge(&check, Instant::now(), None, now)), "no TLS certificate");
    }

    #[tokio::test]
    async fn the_verify_policy_rejects_a_self_signed_certificate() {
        for (fixture, tls) in [(STARTTLS, SmtpTls::Starttls), (IMPLICIT, SmtpTls::Tls)] {
            let (port, _) = serve(fixture).await;
            let check =
                SmtpCheck { security: security(tls, TlsPolicy::Verify, None), ..check(port, tls) };
            let outcome = run(&check).await;
            let reason = reason(&outcome);
            assert!(reason.starts_with("TLS handshake failed: "), "{reason}");
            assert!(reason.contains("certificate"), "{reason}");
            assert_eq!(outcome.cert_expires_at, None);
        }
    }

    #[tokio::test]
    async fn starttls_must_be_offered_and_accepted() {
        let (port, seen) = serve(PLAIN).await;
        let outcome = run(&check(port, SmtpTls::Starttls)).await;
        assert_eq!(reason(&outcome), "the server does not offer STARTTLS");
        assert_eq!(seen.await.unwrap(), ["EHLO [127.0.0.1]"]);

        let (port, _) =
            serve(Fixture { starttls: "454 4.7.0 TLS not available\r\n", ..STARTTLS }).await;
        let outcome = run(&check(port, SmtpTls::Starttls)).await;
        assert_eq!(reason(&outcome), "unexpected STARTTLS reply `454 4.7.0 TLS not available`");
    }

    /// Lines sent along with the STARTTLS reply would otherwise be read as
    /// if they came over TLS (CVE-2011-0411). TCP keeps no write boundaries,
    /// so the extra line may also arrive later and break the handshake: down
    /// either way.
    #[tokio::test]
    async fn data_after_the_starttls_reply_is_refused() {
        let fixture = Fixture { starttls: "220 go ahead\r\n250 injected\r\n", ..STARTTLS };
        let (port, _) = serve(fixture).await;
        let outcome = run(&check(port, SmtpTls::Starttls)).await;
        assert_ne!(outcome.verdict, Verdict::Up);
    }

    #[tokio::test]
    async fn data_buffered_after_a_reply_is_refused() {
        let mut conn = BufReader::new(&b"220 go ahead\r\n250 injected\r\n"[..]);
        read_reply(&mut conn, "STARTTLS reply").await.unwrap();
        let err = nothing_buffered(&conn, "STARTTLS reply").unwrap_err();
        assert_eq!(err.to_string(), "the server sent data after its STARTTLS reply");
        read_reply(&mut conn, "next reply").await.unwrap();
        assert!(nothing_buffered(&conn, "next reply").is_ok());
    }

    #[tokio::test]
    async fn a_refusing_server_is_down_with_its_reply() {
        let (port, _) = serve(Fixture { greeting: "554 5.3.2 no service here\r\n", ..PLAIN }).await;
        let outcome = run(&check(port, SmtpTls::None)).await;
        assert_eq!(reason(&outcome), "unexpected greeting `554 5.3.2 no service here`");

        let (port, _) = serve(Fixture { ehlo: "550 go away\r\n", ..PLAIN }).await;
        let outcome = run(&check(port, SmtpTls::None)).await;
        assert_eq!(reason(&outcome), "unexpected EHLO reply `550 go away`");
    }

    #[tokio::test]
    async fn a_garbled_or_missing_greeting_is_down() {
        for (greeting, expected) in [
            ("hello\r\n", "malformed greeting `hello`"),
            ("220-a\r\n250 b\r\n", "malformed greeting `250 b`"),
            ("220 cut", "incomplete greeting `220 cut`"),
            ("", "the server closed the connection before its greeting"),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            tokio::spawn(async move {
                let (mut tcp, _) = listener.accept().await.unwrap();
                tcp.write_all(greeting.as_bytes()).await.unwrap();
            });
            let outcome = run(&check(port, SmtpTls::None)).await;
            assert_eq!(reason(&outcome), expected, "{greeting:?}");
        }
    }

    #[tokio::test]
    async fn a_silent_server_times_out_and_a_closed_port_is_down() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let quick = SmtpCheck { timeout: "300ms".parse().unwrap(), ..check(port, SmtpTls::None) };
        assert_eq!(reason(&run(&quick).await), "timed out after 300ms");
        drop(listener);
        let outcome = run(&quick).await;
        let expected = format!("connecting to 127.0.0.1:{port} failed");
        assert!(reason(&outcome).starts_with(&expected), "{outcome:?}");
    }

    #[test]
    fn reply_lines_parse() {
        assert_eq!(parse_line("250-STARTTLS"), Some((250, true, "STARTTLS")));
        assert_eq!(parse_line("250 OK"), Some((250, false, "OK")));
        assert_eq!(parse_line("250"), Some((250, false, "")));
        assert_eq!(parse_line("250é"), None);
        assert_eq!(parse_line("25"), None);
        assert_eq!(parse_line("2x0 OK"), None);
        assert_eq!(parse_line("250_OK"), None);
        let ehlo = Reply { code: 250, lines: vec!["starttls.test".into(), "starttls".into()] };
        assert!(ehlo.offers("STARTTLS"));
        let name_only = Reply { code: 250, lines: vec!["STARTTLS".into(), "SIZE 1".into()] };
        assert!(!name_only.offers("STARTTLS"));
        assert_eq!(Reply { code: 221, lines: vec![String::new()] }.to_string(), "221");
    }

    /// Lines that start like a reply (three digits, then a separator or
    /// anything) as well as arbitrary text, which rarely does.
    fn any_line() -> impl Strategy<Value = String> {
        let separator = prop::sample::select(vec!["", "-", " ", "_", "é", "0"]);
        prop_oneof![
            any::<String>(),
            (0_u16..1000, separator, any::<String>())
                .prop_map(|(code, separator, text)| format!("{code:03}{separator}{text}")),
        ]
    }

    proptest! {
        /// Any line parses or is refused without panicking, and a parsed one
        /// is its code, its separator and its text, in that order.
        #[test]
        fn any_line_parses_without_panicking(line in any_line()) {
            if let Some((code, more, text)) = parse_line(&line) {
                let separator = match (more, text.is_empty() && line.len() == 3) {
                    (true, _) => "-",
                    (false, true) => "",
                    (false, false) => " ",
                };
                prop_assert_eq!(format!("{code:03}{separator}{text}"), line);
            }
        }
    }
}
