//! The Redis check: a connection that answers `PING` within the timeout,
//! after `AUTH` and `SELECT` when the URL asks for them.
//!
//! It speaks just enough RESP for those three commands, so it needs no
//! client library. A `rediss://` URL connects over TLS, checking the
//! certificate as the check's `tls` policy says, and records its expiry.

use std::time::Instant;

use jiff::Timestamp;
use percent_encoding::percent_decode_str;
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    net::TcpStream,
};
use url::Url;
use valycheck_core::{Outcome, RedisCheck, TlsPolicy};

use crate::{down, sql::finish, tls};

/// The port of a URL that names none, with or without TLS.
const DEFAULT_PORT: u16 = 6379;

/// The longest reply line read; a longer one is cut there.
const MAX_REPLY: u64 = 1024;

/// What the URL asks for: where to connect, and the commands to send before
/// `PING`.
struct Target {
    host: String,
    port: u16,
    /// Whether to connect over TLS (`rediss://`).
    tls: bool,
    /// `AUTH` arguments: the username (when not blank) and the password.
    auth: Option<(Option<String>, String)>,
    /// The database to `SELECT`, when the URL has a path.
    db: Option<u32>,
}

/// Connects to the check's Redis server and sends `PING`.
pub(crate) async fn run(check: &RedisCheck) -> Outcome {
    let target = match target(&check.url) {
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

fn target(url: &str) -> Result<Target, String> {
    let url = Url::parse(url).map_err(|e| e.to_string())?;
    let tls = match url.scheme() {
        "redis" => false,
        "rediss" => true,
        other => return Err(format!("the scheme must be redis or rediss, not {other}")),
    };
    let host = url.host_str().filter(|h| !h.is_empty()).ok_or("no host")?;
    let decode = |text: &str| {
        percent_decode_str(text).decode_utf8().map(String::from).map_err(|e| e.to_string())
    };
    let auth = match url.password() {
        Some(password) => {
            let user = Some(decode(url.username())?).filter(|u| !u.is_empty());
            Some((user, decode(password)?))
        }
        None => None,
    };
    let db = match url.path().trim_start_matches('/') {
        "" => None,
        db => Some(db.parse().map_err(|_| format!("`{db}` is not a database number"))?),
    };
    Ok(Target {
        host: host.trim_start_matches('[').trim_end_matches(']').to_owned(),
        port: url.port().unwrap_or(DEFAULT_PORT),
        tls,
        auth,
        db,
    })
}

/// Connects, over TLS for `rediss://`, and sends the commands, setting
/// `cert_expires_at` to the server certificate's expiry once TLS is up.
async fn session(
    target: &Target,
    policy: TlsPolicy,
    cert_expires_at: &mut Option<Timestamp>,
) -> Result<(), String> {
    let addr = format!("{}:{}", target.host, target.port);
    let tcp = TcpStream::connect((target.host.as_str(), target.port))
        .await
        .map_err(|e| format!("connecting to {addr} failed: {e}"))?;
    if !target.tls {
        return commands(target, tcp).await;
    }
    let stream = tls::connect(tcp, &target.host, policy).await?;
    *cert_expires_at = tls::expiry(&stream);
    commands(target, stream).await
}

/// `AUTH` and `SELECT` as the target asks, then `PING`.
async fn commands<S: AsyncRead + AsyncWrite + Unpin>(
    target: &Target,
    stream: S,
) -> Result<(), String> {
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
) -> Result<(), String> {
    let command = args.first().copied().unwrap_or_default();
    let stream = conn.get_mut();
    stream.write_all(&encode(args)).await.map_err(|e| format!("sending {command} failed: {e}"))?;
    // A TLS stream holds written data until flushed.
    stream.flush().await.map_err(|e| format!("sending {command} failed: {e}"))?;
    let mut line = Vec::new();
    (&mut *conn)
        .take(MAX_REPLY)
        .read_until(b'\n', &mut line)
        .await
        .map_err(|e| format!("reading the {command} reply failed: {e}"))?;
    if line.is_empty() {
        return Err(format!("the server closed the connection after {command}"));
    }
    let Some(reply) = line.strip_suffix(b"\r\n") else {
        let partial = String::from_utf8_lossy(&line);
        return Err(format!("incomplete {command} reply `{}`", partial.trim_end()));
    };
    let reply = String::from_utf8_lossy(reply);
    match reply.split_at_checked(1) {
        Some(("+", text)) if text == want => Ok(()),
        Some(("-", error)) => Err(format!("{command} failed: {error}")),
        _ => Err(format!("unexpected {command} reply `{reply}`")),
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
    use tokio::{net::TcpListener, task::JoinHandle};
    use valycheck_core::{DatabaseCheck, Verdict};

    use super::*;
    use crate::{
        container::{Container, until_up},
        tests::reason,
        tls::tests::{NOT_AFTER, acceptor},
    };

    const PASSWORD: &str = "s3cret-pw";

    fn check(url: &str) -> RedisCheck {
        RedisCheck {
            url: url.to_owned(),
            timeout: "300ms".parse().unwrap(),
            tls: TlsPolicy::Verify,
        }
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
        run(&check(&format!("redis://:{PASSWORD}@{addr}"))).await;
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

    #[test]
    fn urls_parse_into_targets() {
        let plain = target("redis://cache").unwrap();
        assert_eq!((plain.host.as_str(), plain.port, plain.db), ("cache", DEFAULT_PORT, None));
        assert!(plain.auth.is_none());
        let full = target("redis://:pw@[::1]:7000/0").unwrap();
        assert_eq!((full.host.as_str(), full.port, full.db), ("::1", 7000, Some(0)));
        assert_eq!(full.auth, Some((None, "pw".to_owned())));
        assert!(!plain.tls);
        let secure = target("rediss://cache").unwrap();
        assert_eq!((secure.port, secure.tls), (DEFAULT_PORT, true));
        for (url, error) in [
            ("http://cache", "the scheme must be redis or rediss, not http"),
            ("redis:///0", "no host"),
            ("redis://cache/x", "`x` is not a database number"),
            ("redis://cache:99999", "invalid port number"),
        ] {
            assert_eq!(target(url).err().as_deref(), Some(error), "{url}");
        }
    }

    #[tokio::test]
    async fn rediss_follows_the_tls_policy_and_records_the_expiry() {
        let expiry: Timestamp = NOT_AFTER.parse().unwrap();
        let tls_check = |addr: &str, tls| RedisCheck {
            url: format!("rediss://:{PASSWORD}@{addr}"),
            timeout: "5s".parse().unwrap(),
            tls,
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
        let with = |password: &str| RedisCheck {
            url: format!("redis://:{password}@{}/1", redis.addr),
            timeout: DatabaseCheck::DEFAULT_TIMEOUT,
            tls: TlsPolicy::Verify,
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
