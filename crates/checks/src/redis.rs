//! The Redis check: a connection that answers `PING` within the timeout,
//! after `AUTH` and `SELECT` when the URL asks for them.
//!
//! It speaks just enough RESP for those three commands, so it needs no
//! client library.

use std::time::Instant;

use percent_encoding::percent_decode_str;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
};
use url::Url;
use valycheck_core::{Outcome, RedisCheck};

use crate::{down, sql::finish};

/// The port of a URL that names none.
const DEFAULT_PORT: u16 = 6379;

/// The longest reply line read; a longer one is cut there.
const MAX_REPLY: u64 = 1024;

/// What the URL asks for: where to connect, and the commands to send before
/// `PING`.
struct Target {
    host: String,
    port: u16,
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
    finish(check.timeout.as_duration(), start, session(&target)).await
}

fn target(url: &str) -> Result<Target, String> {
    let url = Url::parse(url).map_err(|e| e.to_string())?;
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
        auth,
        db,
    })
}

async fn session(target: &Target) -> Result<(), String> {
    let addr = format!("{}:{}", target.host, target.port);
    let stream = TcpStream::connect((target.host.as_str(), target.port))
        .await
        .map_err(|e| format!("connecting to {addr} failed: {e}"))?;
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
async fn expect(conn: &mut BufReader<TcpStream>, args: &[&str], want: &str) -> Result<(), String> {
    let command = args.first().copied().unwrap_or_default();
    conn.get_mut()
        .write_all(&encode(args))
        .await
        .map_err(|e| format!("sending {command} failed: {e}"))?;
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
    };

    const PASSWORD: &str = "s3cret-pw";

    fn check(url: &str) -> RedisCheck {
        RedisCheck { url: url.to_owned(), timeout: "300ms".parse().unwrap() }
    }

    /// A server that answers one connection's commands with `replies`, in
    /// order, then closes it; the handle yields every byte it was sent.
    async fn server(replies: &'static [&'static str]) -> (String, JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let handle = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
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
            }
            String::from_utf8(received).unwrap()
        });
        (addr, handle)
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
        for (url, error) in [
            ("redis:///0", "no host"),
            ("redis://cache/x", "`x` is not a database number"),
            ("redis://cache:99999", "invalid port number"),
        ] {
            assert_eq!(target(url).err().as_deref(), Some(error), "{url}");
        }
    }

    #[tokio::test]
    #[ignore = "starts a Redis container: needs Docker (ops qa runs it)"]
    async fn redis_container() {
        let args = ["redis-server", "--requirepass", PASSWORD];
        let Some(redis) = Container::start("redis:7-alpine", 6379, &[], &args) else { return };
        let with = |password: &str| RedisCheck {
            url: format!("redis://:{password}@{}/1", redis.addr),
            timeout: DatabaseCheck::DEFAULT_TIMEOUT,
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
