//! The Redis check: a connection that answers `PING` within the timeout,
//! after `AUTH` and `SELECT` when the URL asks for them.
//!
//! It speaks just enough RESP for those three commands, so it needs no
//! client library. A `rediss://` URL connects over TLS, checking the
//! certificate as the check's `tls` policy says, and records its expiry.

use std::{fmt, io, time::Instant};

use jiff::Timestamp;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use valycheck_core::{Outcome, RedisCheck, TlsPolicy};

use crate::{
    down,
    endpoint::{ConnectError, Endpoint, Schemes, UrlError},
    finish,
    tls::Alpn,
};

/// The port of a URL that names none, with or without TLS.
const DEFAULT_PORT: u16 = 6379;

/// `redis://`, and `rediss://` over TLS.
const SCHEMES: Schemes =
    Schemes { plain: "redis", secure: "rediss", port: DEFAULT_PORT, secure_port: DEFAULT_PORT };

/// The longest reply line read; a longer one is cut there.
const MAX_REPLY: u64 = 1024;

/// What the URL asks for: where to connect, and the commands to send before
/// `PING`.
struct Target {
    endpoint: Endpoint,
    /// `AUTH` arguments: the username (when not blank) and the password.
    auth: Option<(Option<String>, String)>,
    /// The database to `SELECT`, when the URL has a path.
    db: Option<u32>,
}

/// Why the check is down; its `Display` is the reason.
#[derive(Debug)]
enum Error {
    Url(UrlError),
    Database(String),
    Connect(ConnectError),
    Send {
        command: String,
        source: io::Error,
    },
    Read {
        command: String,
        source: io::Error,
    },
    Closed {
        command: String,
    },
    Incomplete {
        command: String,
        reply: String,
    },
    /// The server answered with an error reply, as it wrote it.
    Refused {
        command: String,
        error: String,
    },
    Unexpected {
        command: String,
        reply: String,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Url(err) => write!(f, "{err}"),
            Self::Database(db) => write!(f, "`{db}` is not a database number"),
            Self::Connect(err) => write!(f, "{err}"),
            Self::Send { command, source } => write!(f, "sending {command} failed: {source}"),
            Self::Read { command, source } => {
                write!(f, "reading the {command} reply failed: {source}")
            }
            Self::Closed { command } => {
                write!(f, "the server closed the connection after {command}")
            }
            Self::Incomplete { command, reply } => {
                write!(f, "incomplete {command} reply `{reply}`")
            }
            Self::Refused { command, error } => write!(f, "{command} failed: {error}"),
            Self::Unexpected { command, reply } => {
                write!(f, "unexpected {command} reply `{reply}`")
            }
        }
    }
}

impl std::error::Error for Error {}

/// Connects to the check's Redis server and sends `PING`.
pub(crate) async fn run(check: &RedisCheck) -> Outcome {
    let target = match target(check.url()) {
        Ok(target) => target,
        Err(reason) => return down(format!("invalid Redis URL: {reason}")),
    };
    let start = Instant::now();
    // Set once TLS is up, so a check that fails after it still reports the
    // certificate's expiry, as the HTTP and WebSocket checks do.
    let mut cert_expires_at = None;
    let session = session(&target, check.tls, &mut cert_expires_at);
    let mut outcome = finish(check.timeout.as_duration(), start, session).await;
    outcome.cert_expires_at = cert_expires_at;
    outcome
}

fn target(url: &str) -> Result<Target, Error> {
    let endpoint = Endpoint::parse(url, SCHEMES).map_err(Error::Url)?;
    let auth = match endpoint.password().map_err(Error::Url)? {
        Some(password) => {
            let user = Some(endpoint.username().map_err(Error::Url)?).filter(|u| !u.is_empty());
            Some((user, password))
        }
        None => None,
    };
    let db = match endpoint.url.path().trim_start_matches('/') {
        "" => None,
        db => Some(db.parse().map_err(|_| Error::Database(db.to_owned()))?),
    };
    Ok(Target { endpoint, auth, db })
}

/// Connects, over TLS for `rediss://`, and sends the commands, setting
/// `cert_expires_at` to the server certificate's expiry once TLS is up.
async fn session(
    target: &Target,
    policy: TlsPolicy,
    cert_expires_at: &mut Option<Timestamp>,
) -> Result<(), Error> {
    let (stream, expires_at) =
        target.endpoint.connect(policy, Alpn::None).await.map_err(Error::Connect)?;
    *cert_expires_at = expires_at;
    commands(target, stream).await
}

/// `AUTH` and `SELECT` as the target asks, then `PING`.
async fn commands<S: AsyncRead + AsyncWrite + Unpin>(
    target: &Target,
    stream: S,
) -> Result<(), Error> {
    let mut conn = BufReader::new(stream);
    if let Some((user, password)) = &target.auth {
        let mut args = vec!["AUTH"];
        args.extend(user.as_deref());
        args.push(password);
        expect(&mut conn, &args, "OK").await?;
    }
    if let Some(db) = target.db {
        expect(&mut conn, &["SELECT", &db.to_string()], "OK").await?;
    }
    expect(&mut conn, &["PING"], "PONG").await
}

/// Sends the command `args` and reads its reply, which must be the simple
/// string `want`. An error reply is the reason, as the server wrote it.
async fn expect<S: AsyncRead + AsyncWrite + Unpin>(
    conn: &mut BufReader<S>,
    args: &[&str],
    want: &str,
) -> Result<(), Error> {
    let command = args.first().copied().unwrap_or_default().to_owned();
    let stream = conn.get_mut();
    let sent = async {
        stream.write_all(&encode(args)).await?;
        // A TLS stream holds written data until flushed.
        stream.flush().await
    };
    if let Err(source) = sent.await {
        return Err(Error::Send { command, source });
    }
    let mut line = Vec::new();
    if let Err(source) = (&mut *conn).take(MAX_REPLY).read_until(b'\n', &mut line).await {
        return Err(Error::Read { command, source });
    }
    if line.is_empty() {
        return Err(Error::Closed { command });
    }
    let Some(reply) = line.strip_suffix(b"\r\n") else {
        let reply = String::from_utf8_lossy(&line).trim_end().to_owned();
        return Err(Error::Incomplete { command, reply });
    };
    let reply = String::from_utf8_lossy(reply);
    match reply.split_at_checked(1) {
        Some(("+", text)) if text == want => Ok(()),
        Some(("-", error)) => Err(Error::Refused { command, error: error.to_owned() }),
        _ => Err(Error::Unexpected { command, reply: reply.into_owned() }),
    }
}

/// `args` as a RESP array of bulk strings.
fn encode(args: &[&str]) -> Vec<u8> {
    let mut out = format!("*{}\r\n", args.len()).into_bytes();
    for arg in args {
        out.extend_from_slice(format!("${}\r\n", arg.len()).as_bytes());
        out.extend_from_slice(arg.as_bytes());
        out.extend_from_slice(b"\r\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use proptest::{collection::vec, prelude::*};
    use tokio::{io, net::TcpListener, runtime, task::JoinHandle};
    use valycheck_core::Verdict;

    use super::*;
    use crate::{
        container::{Container, until_up},
        tests::reason,
        tls::tests::{NOT_AFTER, acceptor},
    };

    const PASSWORD: &str = "s3cret-pw";

    fn check(url: &str) -> RedisCheck {
        let mut check = RedisCheck::new(url.to_owned()).unwrap();
        check.timeout = "300ms".parse().unwrap();
        check
    }

    /// A server that answers one connection's commands with `replies`, in
    /// order, then closes it; the handle yields every byte it was sent.
    async fn server(replies: &'static [&'static str]) -> (String, JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let handle = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            answer(stream, replies).await
        });
        (addr, handle)
    }

    /// [`server`] behind TLS, with the self-signed certificate of
    /// [`acceptor`]; the handle yields nothing when the handshake fails.
    async fn tls_server(replies: &'static [&'static str]) -> (String, JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let handle = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            match acceptor().accept(stream).await {
                Ok(tls) => answer(tls, replies).await,
                Err(_) => String::new(),
            }
        });
        (addr, handle)
    }

    /// Answers the commands on `stream` with `replies`, in order; yields
    /// every byte it was sent.
    async fn answer<S: AsyncRead + AsyncWrite + Unpin>(mut stream: S, replies: &[&str]) -> String {
        let mut received = Vec::new();
        let mut start = 0;
        for reply in replies {
            // TCP keeps no command boundaries: read until one whole
            // command has arrived before answering it.
            while frame_len(&received[start..]).is_none() {
                let mut buf = [0_u8; 512];
                let n = stream.read(&mut buf).await.unwrap();
                assert!(n > 0, "the client closed mid-command");
                received.extend_from_slice(&buf[..n]);
            }
            start = start.checked_add(frame_len(&received[start..]).unwrap()).unwrap();
            stream.write_all(reply.as_bytes()).await.unwrap();
            stream.flush().await.unwrap();
        }
        String::from_utf8(received).unwrap()
    }

    /// The length of the RESP array of bulk strings at the start of `buf`,
    /// or `None` while it is incomplete.
    fn frame_len(buf: &[u8]) -> Option<usize> {
        /// The number after a `*` or `$` header, and the bytes after its line.
        fn header(buf: &[u8]) -> Option<(usize, &[u8])> {
            let end = buf.windows(2).position(|w| w == b"\r\n")?;
            let n = std::str::from_utf8(buf.get(1..end)?).ok()?.parse().ok()?;
            Some((n, buf.get(end.checked_add(2)?..)?))
        }
        let (count, mut rest) = header(buf)?;
        for _ in 0..count {
            let (len, data) = header(rest)?;
            rest = data.get(len.checked_add(2)?..)?;
        }
        buf.len().checked_sub(rest.len())
    }

    #[tokio::test]
    async fn a_pong_is_up() {
        let (addr, sent) = server(&["+PONG\r\n"]).await;
        let outcome = run(&check(&format!("redis://{addr}"))).await;
        assert_eq!(outcome.verdict, Verdict::Up);
        assert!(outcome.latency.is_some());
        assert_eq!(sent.await.unwrap(), "*1\r\n$4\r\nPING\r\n");
    }

    #[tokio::test]
    async fn the_url_asks_for_auth_and_a_database() {
        let (addr, sent) = server(&["+OK\r\n", "+OK\r\n", "+PONG\r\n"]).await;
        let outcome = run(&check(&format!("redis://app:p%40ss@{addr}/2"))).await;
        assert_eq!(outcome.verdict, Verdict::Up);
        assert_eq!(
            sent.await.unwrap(),
            "*3\r\n$4\r\nAUTH\r\n$3\r\napp\r\n$4\r\np@ss\r\n\
             *2\r\n$6\r\nSELECT\r\n$1\r\n2\r\n\
             *1\r\n$4\r\nPING\r\n"
        );

        let (addr, sent) = server(&["+OK\r\n", "+PONG\r\n"]).await;
        let outcome = run(&check(&format!("redis://:{PASSWORD}@{addr}"))).await;
        assert_eq!(outcome.verdict, Verdict::Up, "{outcome:?}");
        assert!(sent.await.unwrap().starts_with("*2\r\n$4\r\nAUTH\r\n$9\r\ns3cret-pw\r\n"));
    }

    #[tokio::test]
    async fn an_error_reply_is_the_reason() {
        let (addr, _) = server(&["-WRONGPASS invalid username-password pair\r\n"]).await;
        let outcome = run(&check(&format!("redis://:{PASSWORD}@{addr}"))).await;
        assert_eq!(reason(&outcome), "AUTH failed: WRONGPASS invalid username-password pair");
    }

    #[tokio::test]
    async fn anything_but_the_expected_reply_is_down() {
        let (addr, _) = server(&["$4\r\nPONG\r\n"]).await;
        let outcome = run(&check(&format!("redis://{addr}"))).await;
        assert_eq!(reason(&outcome), "unexpected PING reply `$4`");

        let (addr, _) = server(&[""]).await;
        let outcome = run(&check(&format!("redis://{addr}"))).await;
        assert_eq!(reason(&outcome), "the server closed the connection after PING");

        let (addr, _) = server(&["+PONG"]).await;
        let outcome = run(&check(&format!("redis://{addr}"))).await;
        assert_eq!(reason(&outcome), "incomplete PING reply `+PONG`");
    }

    #[tokio::test]
    async fn a_silent_server_times_out_and_a_closed_port_is_down() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let outcome = run(&check(&format!("redis://{addr}"))).await;
        assert_eq!(reason(&outcome), "timed out after 300ms");
        drop(listener);
        let outcome = run(&check(&format!("redis://{addr}"))).await;
        assert!(
            reason(&outcome).starts_with(&format!("connecting to {addr} failed")),
            "{outcome:?}"
        );
    }

    /// Replies that are the one wanted, then anything, as well as arbitrary
    /// bytes.
    fn any_reply() -> impl Strategy<Value = Vec<u8>> {
        prop_oneof![
            vec(any::<u8>(), 0..2048),
            vec(any::<u8>(), 0..16).prop_map(|rest| [&b"+PONG\r\n"[..], &rest].concat()),
        ]
    }

    proptest! {
        /// Any reply is read without panicking or waiting for more, and only
        /// one whose first line is `+PONG` is accepted.
        #[test]
        fn any_reply_is_judged(reply in any_reply()) {
            let rt = runtime::Builder::new_current_thread().build().unwrap();
            let accepted = rt.block_on(async {
                let (client, mut server) = io::duplex(4096);
                server.write_all(&reply).await.unwrap();
                // The server says no more; it still takes the command.
                server.shutdown().await.unwrap();
                expect(&mut BufReader::new(client), &["PING"], "PONG").await.is_ok()
            });
            prop_assert_eq!(accepted, reply.starts_with(b"+PONG\r\n"));
        }
    }

    #[test]
    fn urls_parse_into_targets() {
        let plain = target("redis://cache").unwrap();
        let at = |target: &Target| (target.endpoint.host.clone(), target.endpoint.port, target.db);
        assert_eq!(at(&plain), ("cache".to_owned(), DEFAULT_PORT, None));
        assert!(plain.auth.is_none());
        let full = target("redis://:pw@[::1]:7000/0").unwrap();
        assert_eq!(at(&full), ("::1".to_owned(), 7000, Some(0)));
        assert_eq!(full.auth, Some((None, "pw".to_owned())));
        assert!(!plain.endpoint.tls);
        let secure = target("rediss://cache").unwrap();
        assert_eq!((secure.endpoint.port, secure.endpoint.tls), (DEFAULT_PORT, true));
        for (url, error) in [
            ("http://cache", "the scheme must be redis or rediss, not http"),
            ("redis:///0", "no host"),
            ("redis://cache/x", "`x` is not a database number"),
            ("redis://cache:99999", "invalid port number"),
        ] {
            assert_eq!(target(url).err().map(|e| e.to_string()).as_deref(), Some(error), "{url}");
        }
    }

    #[tokio::test]
    async fn rediss_follows_the_tls_policy_and_records_the_expiry() {
        let expiry: Timestamp = NOT_AFTER.parse().unwrap();
        let tls_check = |addr: &str, tls| {
            let mut check = RedisCheck::new(format!("rediss://:{PASSWORD}@{addr}")).unwrap();
            check.timeout = "5s".parse().unwrap();
            check.tls = tls;
            check
        };

        let (addr, sent) = tls_server(&["+OK\r\n", "+PONG\r\n"]).await;
        let outcome = run(&tls_check(&addr, TlsPolicy::Insecure)).await;
        assert_eq!(outcome.verdict, Verdict::Up, "{outcome:?}");
        assert_eq!(outcome.cert_expires_at, Some(expiry));
        assert_eq!(
            sent.await.unwrap(),
            "*2\r\n$4\r\nAUTH\r\n$9\r\ns3cret-pw\r\n*1\r\n$4\r\nPING\r\n"
        );

        let (addr, _) = tls_server(&["-WRONGPASS invalid username-password pair\r\n"]).await;
        let denied = run(&tls_check(&addr, TlsPolicy::Insecure)).await;
        assert!(reason(&denied).starts_with("AUTH failed: WRONGPASS"), "{denied:?}");
        assert_eq!(denied.cert_expires_at, Some(expiry), "a failed command keeps the expiry");

        let (addr, _) = tls_server(&["+OK\r\n", "+PONG\r\n"]).await;
        let verified = run(&tls_check(&addr, TlsPolicy::Verify)).await;
        assert!(reason(&verified).starts_with("TLS handshake failed: "), "{verified:?}");
        assert_eq!(verified.cert_expires_at, None);
    }

    #[tokio::test]
    #[ignore = "starts a Redis container: needs Docker (ops qa runs it)"]
    async fn redis_container() {
        let args = ["redis-server", "--requirepass", PASSWORD];
        let Some(redis) = Container::start("redis:7-alpine", 6379, &[], &args) else { return };
        let with = |password: &str| {
            RedisCheck::new(format!("redis://:{password}@{}/1", redis.addr)).unwrap()
        };
        let ok = with(PASSWORD);
        let up = until_up(|| run(&ok)).await;
        assert!(up.latency.is_some());
        let denied = run(&with("wrong")).await;
        assert!(reason(&denied).starts_with("AUTH failed: WRONGPASS"), "{denied:?}");
        let anonymous = run(&check(&format!("redis://{}", redis.addr))).await;
        assert!(reason(&anonymous).starts_with("PING failed: NOAUTH"), "{anonymous:?}");
    }
}
