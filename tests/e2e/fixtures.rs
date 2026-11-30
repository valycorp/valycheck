//! Fixture servers for each check kind, on ephemeral local ports.

use std::{
    net::{Ipv4Addr, SocketAddr},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use hickory_resolver::proto::{
    op::{Message, Metadata, ResponseCode},
    rr::{RData, Record, rdata::A},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream, UdpSocket, UnixListener, UnixStream},
    task::JoinHandle,
    time::sleep,
};
use valycheck_core::Verdict;
use valycheck_store::Store;

use crate::harness::{beats, get};

/// How long the slow fixtures take to answer.
pub const SLOW: Duration = Duration::from_millis(300);

/// The address every DNS fixture answer carries.
pub const ADDRESS: Ipv4Addr = Ipv4Addr::new(192, 0, 2, 1);

/// Every other call to a flapping fixture fails, the first passes.
fn flip(calls: &AtomicUsize) -> bool {
    calls.fetch_add(1, Ordering::SeqCst).is_multiple_of(2)
}

/// An HTTP server: `/up` answers 200, `/down` 500, `/flap` 200 and 500 in
/// turn, `/slow` 200 after [`SLOW`].
pub async fn http_server() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            tokio::spawn(answer_http(stream, Arc::clone(&calls)));
        }
    });
    addr
}

async fn answer_http(mut stream: TcpStream, calls: Arc<AtomicUsize>) {
    let mut request = Vec::new();
    let mut buf = [0_u8; 1024];
    while !request.windows(4).any(|w| w == b"\r\n\r\n") {
        match stream.read(&mut buf).await {
            Ok(0) | Err(_) => return,
            Ok(n) => request.extend_from_slice(&buf[..n]),
        }
    }
    let request = String::from_utf8_lossy(&request);
    let path = request.split_whitespace().nth(1).unwrap_or_default();
    let status = match path {
        "/up" => "200 OK",
        "/flap" if flip(&calls) => "200 OK",
        "/down" | "/flap" => "500 Internal Server Error",
        "/slow" => {
            sleep(SLOW).await;
            "200 OK"
        }
        _ => "404 Not Found",
    };
    let response = format!("HTTP/1.1 {status}\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
    let _ = stream.write_all(response.as_bytes()).await;
}

/// A port that takes connections: a listener nobody accepts from, so each
/// connection completes in its backlog. Keep it alive for as long as it is
/// to stay open.
pub async fn open_port() -> TcpListener {
    TcpListener::bind("127.0.0.1:0").await.unwrap()
}

/// A local port nothing listens on, so connections are refused.
pub async fn closed_port() -> u16 {
    open_port().await.local_addr().unwrap().port()
}

/// Opens and closes `port` (open at first, as `listener`) after each beat
/// of `monitor`: closed after an up beat, open after a down one, so the
/// monitor's TCP check flaps.
pub fn flap_with_beats(
    store: Store,
    monitor: &'static str,
    listener: TcpListener,
) -> JoinHandle<()> {
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let mut listener = Some(listener);
        let mut seen = 0;
        loop {
            let beats = beats(&store, monitor).await;
            if let Some(last) = beats.last().filter(|_| beats.len() != seen) {
                seen = beats.len();
                if last.outcome.verdict == Verdict::Up {
                    listener = None;
                } else if listener.is_none() {
                    listener = Some(TcpListener::bind(("127.0.0.1", port)).await.unwrap());
                }
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
}

/// A DNS server over UDP: `up.test.` has an A record ([`ADDRESS`]),
/// `flap.test.` has it on every other query, `slow.test.` has it after
/// [`SLOW`], and every other name is NXDOMAIN.
pub async fn dns_server() -> SocketAddr {
    let socket = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
    let addr = socket.local_addr().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    tokio::spawn(async move {
        let mut buf = [0_u8; 512];
        loop {
            let (len, peer) = socket.recv_from(&mut buf).await.unwrap();
            let query = Message::from_vec(&buf[..len]).unwrap();
            tokio::spawn(answer_dns(Arc::clone(&socket), peer, query, Arc::clone(&calls)));
        }
    });
    addr
}

async fn answer_dns(
    socket: Arc<UdpSocket>,
    peer: SocketAddr,
    query: Message,
    calls: Arc<AtomicUsize>,
) {
    let question = query.queries[0].clone();
    let found = match question.name().to_ascii().as_str() {
        "up.test." => true,
        "flap.test." => flip(&calls),
        "slow.test." => {
            sleep(SLOW).await;
            true
        }
        _ => false,
    };
    let mut reply = Message::response(query.metadata.id, query.metadata.op_code);
    reply.metadata = Metadata::response_from_request(&query.metadata);
    if found {
        reply.add_answer(Record::from_rdata(question.name().clone(), 60, RData::A(A(ADDRESS))));
    } else {
        reply.metadata.response_code = ResponseCode::NXDomain;
    }
    reply.add_query(question);
    let _ = socket.send_to(&reply.to_vec().unwrap(), peer).await;
}

/// Calls `/push/{token}` on `addr` every 300 ms until the test ends, with
/// the query `query(n)` for the push after `n` were accepted.
pub fn pusher(
    addr: SocketAddr,
    token: &'static str,
    query: fn(usize) -> &'static str,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut accepted = 0_usize;
        loop {
            let path = format!("/push/{token}{}", query(accepted));
            // 404 until the scheduler has started the monitor.
            if get(addr, &path, &[]).await.status == 200 {
                accepted = accepted.saturating_add(1);
            }
            sleep(Duration::from_millis(300)).await;
        }
    })
}

/// How a [`redis_server`] answers `PING`.
#[derive(Clone, Copy)]
pub enum Redis {
    /// `+PONG`.
    Up,
    /// `+PONG` and an error in turn.
    Flapping,
    /// `+PONG` after [`SLOW`].
    Slow,
}

/// A Redis server that answers each `PING` as `mode` says.
pub async fn redis_server(mode: Redis) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            tokio::spawn(answer_redis(stream, mode, Arc::clone(&calls)));
        }
    });
    addr
}

async fn answer_redis(mut stream: TcpStream, mode: Redis, calls: Arc<AtomicUsize>) {
    let mut buf = [0_u8; 512];
    while let Ok(1..) = stream.read(&mut buf).await {
        let reply: &[u8] = match mode {
            Redis::Up => b"+PONG\r\n",
            Redis::Flapping if flip(&calls) => b"+PONG\r\n",
            Redis::Flapping => b"-LOADING Redis is loading the dataset in memory\r\n",
            Redis::Slow => {
                sleep(SLOW).await;
                b"+PONG\r\n"
            }
        };
        if stream.write_all(reply).await.is_err() {
            return;
        }
    }
}

/// A mock Docker Engine API on a Unix socket in a new temporary directory,
/// returned with the check's `host`. Container `up` is running and healthy,
/// `down` has exited, `flap` is healthy and unhealthy in turn, `slow` is
/// healthy after [`SLOW`]; any other name is not found.
pub fn docker_server() -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("docker.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            tokio::spawn(answer_docker(stream, Arc::clone(&calls)));
        }
    });
    (dir, format!("unix://{}", socket.display()))
}

async fn answer_docker(mut stream: UnixStream, calls: Arc<AtomicUsize>) {
    let mut request = Vec::new();
    let mut buf = [0_u8; 1024];
    while !request.windows(4).any(|w| w == b"\r\n\r\n") {
        match stream.read(&mut buf).await {
            Ok(0) | Err(_) => return,
            Ok(n) => request.extend_from_slice(&buf[..n]),
        }
    }
    let request = String::from_utf8_lossy(&request);
    let path = request.split_whitespace().nth(1).unwrap_or_default();
    let healthy = r#"{"State":{"Status":"running","Running":true,"Health":{"Status":"healthy"}}}"#;
    let unhealthy =
        r#"{"State":{"Status":"running","Running":true,"Health":{"Status":"unhealthy"}}}"#;
    let (status, body) = match path {
        "/containers/up/json" => ("200 OK", healthy),
        "/containers/down/json" => ("200 OK", r#"{"State":{"Status":"exited","Running":false}}"#),
        "/containers/flap/json" if flip(&calls) => ("200 OK", healthy),
        "/containers/flap/json" => ("200 OK", unhealthy),
        "/containers/slow/json" => {
            sleep(SLOW).await;
            ("200 OK", healthy)
        }
        _ => ("404 Not Found", r#"{"message":"No such container"}"#),
    };
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes()).await;
}

/// How an [`smtp_server`] greets.
#[derive(Clone, Copy)]
pub enum Smtp {
    /// `220`.
    Up,
    /// `554`.
    Down,
    /// `220` and `554` in turn.
    Flapping,
    /// `220` after [`SLOW`].
    Slow,
}

/// A plain-text SMTP server that greets each connection as `mode` says,
/// answers `EHLO` with `250` and `QUIT` with `221`.
pub async fn smtp_server(mode: Smtp) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            tokio::spawn(answer_smtp(stream, mode, Arc::clone(&calls)));
        }
    });
    addr
}

async fn answer_smtp(stream: TcpStream, mode: Smtp, calls: Arc<AtomicUsize>) {
    let up = "220 fixture.test ESMTP\r\n";
    let down = "554 5.3.2 fixture.test no service\r\n";
    let greeting = match mode {
        Smtp::Up => up,
        Smtp::Flapping if flip(&calls) => up,
        Smtp::Down | Smtp::Flapping => down,
        Smtp::Slow => {
            sleep(SLOW).await;
            up
        }
    };
    let mut conn = BufReader::new(stream);
    if conn.get_mut().write_all(greeting.as_bytes()).await.is_err() {
        return;
    }
    let mut line = String::new();
    while let Ok(1..) = conn.read_line(&mut line).await {
        let reply: &[u8] = match line.split_whitespace().next().unwrap_or_default() {
            "EHLO" => b"250-fixture.test\r\n250 8BITMIME\r\n",
            "QUIT" => b"221 bye\r\n",
            _ => b"502 unknown command\r\n",
        };
        if conn.get_mut().write_all(reply).await.is_err() || reply.starts_with(b"221") {
            return;
        }
        line.clear();
    }
}
