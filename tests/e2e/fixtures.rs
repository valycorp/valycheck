//! Fixture servers for each check kind, on ephemeral local ports.

use std::{
    net::{Ipv4Addr, SocketAddr},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{
    Router,
    extract::ws::{self, WebSocket, WebSocketUpgrade},
    http::StatusCode,
    response::IntoResponse,
    routing,
};
use hickory_resolver::proto::{
    op::{Message, Metadata, ResponseCode},
    rr::{RData, Record, rdata::A},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream, UdpSocket, UnixListener, UnixStream},
    task::JoinHandle,
    time::sleep,
};
use tokio_rustls::{
    TlsAcceptor,
    rustls::{ServerConfig, crypto::ring, pki_types::PrivatePkcs8KeyDer},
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

/// A Redis server behind TLS that answers each `PING` with `+PONG`, with the
/// self-signed certificate of [`smtp_tls_server`] (expiring at
/// [`SMTP_CERT_EXPIRY`]).
pub async fn redis_tls_server() -> SocketAddr {
    let acceptor = tls_acceptor();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                let Ok(mut tls) = acceptor.accept(stream).await else { return };
                let mut buf = [0_u8; 512];
                while let Ok(1..) = tls.read(&mut buf).await {
                    if tls.write_all(b"+PONG\r\n").await.is_err() || tls.flush().await.is_err() {
                        return;
                    }
                }
            });
        }
    });
    addr
}

/// How an [`mqtt_server`] answers `CONNECT`.
#[derive(Clone, Copy)]
pub enum Mqtt {
    /// Accepted.
    Up,
    /// Accepted and refused (server unavailable) in turn.
    Flapping,
    /// Accepted after [`SLOW`].
    Slow,
}

/// An MQTT broker speaking just enough MQTT 3.1.1: it answers `CONNECT` as
/// `mode` says and every `SUBSCRIBE` with a `SUBACK` and one message,
/// `online`, on the topic subscribed to.
pub async fn mqtt_server(mode: Mqtt) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            tokio::spawn(answer_mqtt(stream, mode, Arc::clone(&calls)));
        }
    });
    addr
}

/// An [`mqtt_server`] that always accepts, behind TLS with the
/// [`tls_acceptor`]'s certificate.
pub async fn mqtts_server() -> SocketAddr {
    let acceptor = tls_acceptor();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let (acceptor, calls) = (acceptor.clone(), Arc::clone(&calls));
            tokio::spawn(async move {
                if let Ok(tls) = acceptor.accept(stream).await {
                    answer_mqtt(tls, Mqtt::Up, calls).await;
                }
            });
        }
    });
    addr
}

async fn answer_mqtt<S: AsyncRead + AsyncWrite + Unpin>(
    mut stream: S,
    mode: Mqtt,
    calls: Arc<AtomicUsize>,
) {
    while let Some((first, body)) = read_mqtt(&mut stream).await {
        let reply = match first & 0xF0 {
            0x10 => {
                let code = match mode {
                    Mqtt::Up => 0,
                    Mqtt::Flapping if flip(&calls) => 0,
                    Mqtt::Flapping => 3,
                    Mqtt::Slow => {
                        sleep(SLOW).await;
                        0
                    }
                };
                vec![0x20, 0x02, 0x00, code]
            }
            0x80 => {
                // The packet id, then the first topic filter after its length.
                let (id, filter) = body.split_at(2);
                let len = usize::from(u16::from_be_bytes([filter[0], filter[1]]));
                let filter = std::str::from_utf8(&filter[2..len.checked_add(2).unwrap()]).unwrap();
                // A topic the filter matches: wildcards are not allowed in one.
                let topic = filter.split('/').map(|level| match level {
                    "+" | "#" => "door",
                    level => level,
                });
                let topic = topic.collect::<Vec<_>>().join("/");
                // A PUBLISH body: the topic with its length, then the payload.
                let mut publish = u16::try_from(topic.len()).unwrap().to_be_bytes().to_vec();
                publish.extend_from_slice(topic.as_bytes());
                publish.extend_from_slice(b"online");
                let publish_len = u8::try_from(publish.len()).unwrap();
                let mut reply = vec![0x90, 0x03, id[0], id[1], 0x00, 0x30, publish_len];
                reply.extend(publish);
                reply
            }
            _ => continue,
        };
        if stream.write_all(&reply).await.is_err() || stream.flush().await.is_err() {
            return;
        }
    }
}

/// One MQTT packet: its first byte and its body; `None` once the client
/// has gone.
async fn read_mqtt<S: AsyncRead + Unpin>(stream: &mut S) -> Option<(u8, Vec<u8>)> {
    let first = stream.read_u8().await.ok()?;
    let mut len = 0_usize;
    for shift in [0, 7, 14, 21] {
        let byte = stream.read_u8().await.ok()?;
        len |= usize::from(byte & 0x7F).checked_shl(shift)?;
        if byte & 0x80 == 0 {
            break;
        }
    }
    let mut body = vec![0; len];
    stream.read_exact(&mut body).await.ok()?;
    Some((first, body))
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

/// When the self-signed certificate of the [`smtp_tls_server`] and the
/// [`mqtts_server`] expires.
pub const SMTP_CERT_EXPIRY: &str = "2100-01-02T00:00:00Z";

/// An SMTP server behind TLS, with a self-signed certificate for 127.0.0.1
/// that expires at [`SMTP_CERT_EXPIRY`]: TLS starts at once when `implicit`
/// (SMTPS), otherwise after `STARTTLS`.
pub async fn smtp_tls_server(implicit: bool) -> SocketAddr {
    let acceptor = tls_acceptor();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                if implicit {
                    if let Ok(tls) = acceptor.accept(stream).await {
                        smtp_session(tls, true, false).await;
                    }
                } else if let Some(stream) = smtp_session(stream, true, true).await
                    && let Ok(tls) = acceptor.accept(stream).await
                {
                    smtp_session(tls, false, false).await;
                }
            });
        }
    });
    addr
}

/// A TLS acceptor with a self-signed certificate for 127.0.0.1 that expires
/// at [`SMTP_CERT_EXPIRY`].
fn tls_acceptor() -> TlsAcceptor {
    let mut params = rcgen::CertificateParams::new(vec!["127.0.0.1".to_owned()]).unwrap();
    params.not_after = rcgen::date_time_ymd(2100, 1, 2);
    let key = rcgen::KeyPair::generate().unwrap();
    let cert = params.self_signed(&key).unwrap();
    let config = ServerConfig::builder_with_provider(Arc::new(ring::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![cert.der().clone()],
            PrivatePkcs8KeyDer::from(key.serialize_der()).into(),
        )
        .unwrap();
    TlsAcceptor::from(Arc::new(config))
}

/// Talks SMTP on `stream`, greeting first when `greet`. With
/// `offer_starttls`, `EHLO` offers it and `STARTTLS` yields the stream for
/// the handshake.
async fn smtp_session<S: AsyncRead + AsyncWrite + Unpin>(
    stream: S,
    greet: bool,
    offer_starttls: bool,
) -> Option<S> {
    let mut conn = BufReader::new(stream);
    if greet {
        conn.get_mut().write_all(b"220 fixture.test ESMTP\r\n").await.ok()?;
    }
    let mut line = String::new();
    while conn.read_line(&mut line).await.ok()? > 0 {
        let reply: &[u8] = match line.split_whitespace().next().unwrap_or_default() {
            "EHLO" if offer_starttls => b"250-fixture.test\r\n250 STARTTLS\r\n",
            "EHLO" => b"250-fixture.test\r\n250 8BITMIME\r\n",
            "STARTTLS" if offer_starttls => {
                conn.get_mut().write_all(b"220 go ahead\r\n").await.ok()?;
                return Some(conn.into_inner());
            }
            "QUIT" => b"221 bye\r\n",
            _ => b"502 unknown command\r\n",
        };
        conn.get_mut().write_all(reply).await.ok()?;
        if reply.starts_with(b"221") {
            return None;
        }
        line.clear();
    }
    None
}

/// The OID prefix the [`snmp_agent`] serves, followed by one arc that
/// picks the answer.
pub const SNMP_PREFIX: &str = "1.3.6.1.4.1.99999";

/// An SNMP v2c agent over UDP. Under [`SNMP_PREFIX`], arc `1` is the
/// INTEGER 1, `2` is 2, `3` is 1 and 2 in turn, `4` is 1 after [`SLOW`];
/// any other object is `noSuchObject`.
pub async fn snmp_agent() -> SocketAddr {
    let socket = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
    let addr = socket.local_addr().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    tokio::spawn(async move {
        let mut buf = [0_u8; 1500];
        loop {
            let (len, peer) = socket.recv_from(&mut buf).await.unwrap();
            let request = buf[..len].to_vec();
            tokio::spawn(answer_snmp(Arc::clone(&socket), peer, request, Arc::clone(&calls)));
        }
    });
    addr
}

/// One BER type-length-value off the front of `bytes`: its tag, its value
/// and the bytes after it. The check's requests use short-form lengths only.
fn ber_read(bytes: &[u8]) -> (u8, &[u8], &[u8]) {
    let len = usize::from(bytes[1]);
    assert!(len < 0x80, "a long-form length");
    (bytes[0], &bytes[2..2 + len], &bytes[2 + len..])
}

fn ber(tag: u8, value: &[u8]) -> Vec<u8> {
    [&[tag, u8::try_from(value.len()).unwrap()][..], value].concat()
}

async fn answer_snmp(
    socket: Arc<UdpSocket>,
    peer: SocketAddr,
    request: Vec<u8>,
    calls: Arc<AtomicUsize>,
) {
    let (_, message, _) = ber_read(&request);
    let (_, _version, rest) = ber_read(message);
    let (_, community, rest) = ber_read(rest);
    let (_, pdu, _) = ber_read(rest);
    let (_, id, rest) = ber_read(pdu);
    let (_, _error_status, rest) = ber_read(rest);
    let (_, _error_index, rest) = ber_read(rest);
    let (_, varbinds, _) = ber_read(rest);
    let (_, varbind, _) = ber_read(varbinds);
    let (_, oid, _) = ber_read(varbind);
    let prefix: Vec<u8> = [0x2b, 0x06, 0x01, 0x04, 0x01, 0x86, 0x8d, 0x1f].to_vec();
    let arc = oid.strip_prefix(prefix.as_slice()).and_then(|arc| arc.first().copied());
    let value = match arc {
        Some(1) => ber(0x02, &[1]),
        Some(2) => ber(0x02, &[2]),
        Some(3) => ber(0x02, &[if flip(&calls) { 1 } else { 2 }]),
        Some(4) => {
            sleep(SLOW).await;
            ber(0x02, &[1])
        }
        _ => ber(0x80, &[]),
    };
    let varbind = ber(0x30, &[ber(0x06, oid), value].concat());
    let pdu = [ber(0x02, id), ber(0x02, &[0]), ber(0x02, &[0]), ber(0x30, &varbind)].concat();
    let message = [ber(0x02, &[1]), ber(0x04, community), ber(0xa2, &pdu)].concat();
    let _ = socket.send_to(&ber(0x30, &message), peer).await;
}

/// A WebSocket server: `/up` upgrades and echoes text, `/flap` upgrades
/// and answers 503 in turn, `/slow` upgrades after [`SLOW`]; any other
/// path is a 404.
pub async fn websocket_server() -> SocketAddr {
    let calls = Arc::new(AtomicUsize::new(0));
    let app = Router::new()
        .route("/up", routing::get(|ws: WebSocketUpgrade| async move { ws.on_upgrade(echo) }))
        .route(
            "/flap",
            routing::get(move |ws: WebSocketUpgrade| {
                let calls = Arc::clone(&calls);
                async move {
                    if flip(&calls) {
                        ws.on_upgrade(echo).into_response()
                    } else {
                        StatusCode::SERVICE_UNAVAILABLE.into_response()
                    }
                }
            }),
        )
        .route(
            "/slow",
            routing::get(|ws: WebSocketUpgrade| async move {
                sleep(SLOW).await;
                ws.on_upgrade(echo)
            }),
        );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    addr
}

async fn echo(mut socket: WebSocket) {
    while let Some(Ok(message)) = socket.recv().await {
        if let ws::Message::Text(_) = message
            && socket.send(message).await.is_err()
        {
            return;
        }
    }
}
