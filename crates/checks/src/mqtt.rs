//! The MQTT check: a broker that accepts an MQTT 3.1.1 connection within the
//! timeout and, when the check names a topic, delivers a message on it (a
//! retained one counts) whose payload holds the check's `contains` text.
//!
//! It speaks just enough MQTT for that (`CONNECT`, `SUBSCRIBE`, reading
//! `PUBLISH`, `DISCONNECT`), so it needs no client library. `mqtts://`
//! speaks it over TLS, set up as the SMTP check does (see [`crate::tls`]),
//! and records the broker certificate's expiry.

use std::{
    fmt, io,
    sync::atomic::{AtomicU64, Ordering},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    time,
};
use valycheck_core::{MqttCheck, Outcome, Verdict};

use crate::{
    Certificate, down,
    endpoint::{ConnectError, Endpoint, Schemes, UrlError},
    tls::Alpn,
};

/// The port of an `mqtt://` URL that names none.
const DEFAULT_PORT: u16 = 1883;

/// The port of an `mqtts://` URL that names none.
const DEFAULT_TLS_PORT: u16 = 8883;

/// `mqtt://`, and `mqtts://` over TLS.
const SCHEMES: Schemes =
    Schemes { plain: "mqtt", secure: "mqtts", port: DEFAULT_PORT, secure_port: DEFAULT_TLS_PORT };

/// The largest packet read; a broker sending a larger one is down.
const MAX_PACKET: usize = 1 << 20;

/// The id of the one `SUBSCRIBE` the check sends.
const PACKET_ID: u16 = 1;

/// Packet types, as the high nibble of the fixed header's first byte.
const CONNACK: u8 = 2;
const PUBLISH: u8 = 3;
const SUBACK: u8 = 9;

/// What the URL asks for: where to connect, and as whom.
struct Target {
    endpoint: Endpoint,
    /// The username (possibly empty) and the password, when the URL has them.
    login: Option<(String, Option<String>)>,
}

/// Why the check is down; its `Display` is the reason.
#[derive(Debug)]
enum Error {
    Url(UrlError),
    Path,
    Connect(ConnectError),
    FieldTooLong,
    PacketTooLarge,
    Send {
        what: &'static str,
        source: io::Error,
    },
    Closed {
        after: &'static str,
    },
    Read {
        after: &'static str,
        source: io::Error,
    },
    MalformedLength,
    Oversized(usize),
    NotConnack(u8),
    /// A `CONNACK` with this non-zero return code.
    Refused(u8),
    ShortConnack,
    SubscriptionRefused(String),
    ShortSuback,
    MalformedPublish,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Url(err) => write!(f, "{err}"),
            Self::Path => f.write_str("it must not have a path"),
            Self::Connect(err) => write!(f, "{err}"),
            Self::FieldTooLong => f.write_str("a field is longer than 65535 bytes"),
            Self::PacketTooLarge => f.write_str("the packet is too large"),
            Self::Send { what, source } => write!(f, "sending {what} failed: {source}"),
            Self::Closed { after } => write!(f, "the broker closed the connection after {after}"),
            Self::Read { after, source } => {
                write!(f, "reading the reply to {after} failed: {source}")
            }
            Self::MalformedLength => f.write_str("the broker sent a malformed packet length"),
            Self::Oversized(len) => {
                write!(f, "the broker sent a {len}-byte packet, over the 1 MiB limit")
            }
            Self::NotConnack(kind) => {
                write!(f, "expected CONNACK, the broker sent packet type {kind}")
            }
            Self::Refused(code) => {
                write!(f, "the broker refused the connection: {}", refusal(*code))
            }
            Self::ShortConnack => f.write_str("the broker sent a short CONNACK"),
            Self::SubscriptionRefused(topic) => {
                write!(f, "the broker refused the subscription to `{topic}`")
            }
            Self::ShortSuback => f.write_str("the broker sent a short SUBACK"),
            Self::MalformedPublish => f.write_str("the broker sent a malformed PUBLISH"),
        }
    }
}

impl std::error::Error for Error {}

/// Connects to the check's broker and, when it names a topic, waits for a
/// message on it.
pub(crate) async fn run(check: &MqttCheck) -> Outcome {
    let target = match target(check.url()) {
        Ok(target) => target,
        Err(reason) => return down(format!("invalid MQTT URL: {reason}")),
    };
    let timeout = check.timeout.as_duration();
    let start = Instant::now();
    let mut progress = Progress::default();
    let result = time::timeout(timeout, session(&target, check, &mut progress)).await;
    let verdict = match (result, &check.subscription) {
        (Ok(Ok(())), _) => Verdict::Up,
        (Ok(Err(err)), _) => Verdict::Down { reason: err.to_string() },
        (Err(_elapsed), Some(sub)) if progress.subscribed => Verdict::Down {
            reason: match (sub.topic(), sub.contains()) {
                (topic, Some(text)) => {
                    format!("no message on `{topic}` containing `{text}` within {timeout:?}")
                }
                (topic, None) => format!("no message on `{topic}` within {timeout:?}"),
            },
        },
        (Err(_elapsed), _) => Verdict::Down { reason: format!("timed out after {timeout:?}") },
    };
    let latency = (verdict == Verdict::Up).then(|| start.elapsed());
    Outcome { verdict, latency, cert_expires_at: progress.certificate.expires_at }
}

/// How far a session got, kept when it fails or times out.
#[derive(Default)]
struct Progress {
    /// Set once TLS is up, as [`Certificate`] explains.
    certificate: Certificate,
    /// Set once `SUBSCRIBE` is sent, so a timeout reads as no message.
    subscribed: bool,
}

fn target(url: &str) -> Result<Target, Error> {
    let endpoint = Endpoint::parse(url, SCHEMES).map_err(Error::Url)?;
    if !matches!(endpoint.url.path(), "" | "/") {
        return Err(Error::Path);
    }
    let password = endpoint.password().map_err(Error::Url)?;
    let login = match (endpoint.url.username(), password) {
        ("", None) => None,
        (_, password) => Some((endpoint.username().map_err(Error::Url)?, password)),
    };
    Ok(Target { endpoint, login })
}

/// Connects, over TLS for `mqtts://`, and runs the conversation, recording
/// the broker certificate's expiry in `progress` once TLS is up.
async fn session(target: &Target, check: &MqttCheck, progress: &mut Progress) -> Result<(), Error> {
    let (stream, expires_at) =
        target.endpoint.connect(check.tls, Alpn::None).await.map_err(Error::Connect)?;
    progress.certificate.expires_at = expires_at;
    conversation(BufReader::new(stream), target, check, progress).await
}

/// `CONNECT` and, when the check names a topic, `SUBSCRIBE` and the wait for
/// a message, on a connected `conn`.
async fn conversation<S: AsyncRead + AsyncWrite + Unpin>(
    mut conn: BufReader<S>,
    target: &Target,
    check: &MqttCheck,
    progress: &mut Progress,
) -> Result<(), Error> {
    let keep_alive = check.timeout.as_duration().as_secs().saturating_add(1);
    send(&mut conn, "CONNECT", &connect(target, u16::try_from(keep_alive).unwrap_or(u16::MAX))?)
        .await?;
    let (first, body) = read(&mut conn, "CONNECT").await?;
    let kind = first.checked_shr(4).unwrap_or_default();
    if kind != CONNACK {
        return Err(Error::NotConnack(kind));
    }
    match body.get(1) {
        Some(0) => {}
        Some(&code) => return Err(Error::Refused(code)),
        None => return Err(Error::ShortConnack),
    }
    if let Some(sub) = &check.subscription {
        send(&mut conn, "SUBSCRIBE", &subscribe(sub.topic())?).await?;
        progress.subscribed = true;
        wait_for_message(&mut conn, sub.topic(), sub.contains()).await?;
    }
    // A broker that already answered is up whether or not it reads this.
    let _ = send(&mut conn, "DISCONNECT", &[0xE0, 0x00]).await;
    Ok(())
}

/// Reads packets until a `PUBLISH` whose payload holds `contains` (any one
/// when `None`), checking the `SUBACK` on the way.
async fn wait_for_message<S: AsyncRead + AsyncWrite + Unpin>(
    conn: &mut BufReader<S>,
    topic: &str,
    contains: Option<&str>,
) -> Result<(), Error> {
    loop {
        let (first, body) = read(conn, "SUBSCRIBE").await?;
        match first.checked_shr(4).unwrap_or_default() {
            SUBACK => match body.get(2) {
                Some(0x80) => return Err(Error::SubscriptionRefused(topic.to_owned())),
                Some(_) => {}
                None => return Err(Error::ShortSuback),
            },
            PUBLISH => {
                let payload = payload(first, &body).ok_or(Error::MalformedPublish)?;
                let text = String::from_utf8_lossy(payload);
                if contains.is_none_or(|wanted| text.contains(wanted)) {
                    return Ok(());
                }
            }
            _ => {}
        }
    }
}

/// The payload of a `PUBLISH` packet, from its first header byte and its
/// body: after the topic and, at `QoS` 1 or 2, the packet id. The check
/// subscribes at `QoS` 0, but a broker may still send a higher one.
fn payload(first: u8, body: &[u8]) -> Option<&[u8]> {
    let (len, rest) = body.split_first_chunk::<2>()?;
    let rest = rest.get(usize::from(u16::from_be_bytes(*len))..)?;
    if first & 0x06 == 0 { Some(rest) } else { rest.get(2..) }
}

/// What a `CONNACK` return code means.
fn refusal(code: u8) -> String {
    match code {
        1 => "unacceptable protocol version (MQTT 3.1.1 is required)".to_owned(),
        2 => "client identifier rejected".to_owned(),
        3 => "server unavailable".to_owned(),
        4 => "bad user name or password".to_owned(),
        5 => "not authorized".to_owned(),
        code => format!("return code {code}"),
    }
}

/// A `CONNECT` packet: a clean session with a fresh client id, logging in
/// as the URL says.
fn connect(target: &Target, keep_alive: u16) -> Result<Vec<u8>, Error> {
    let mut body = Vec::new();
    put_str(&mut body, b"MQTT")?;
    body.push(4); // protocol level: 3.1.1
    let mut flags = 0x02; // clean session
    if let Some((_, password)) = &target.login {
        flags |= 0x80;
        if password.is_some() {
            flags |= 0x40;
        }
    }
    body.push(flags);
    body.extend_from_slice(&keep_alive.to_be_bytes());
    put_str(&mut body, client_id().as_bytes())?;
    if let Some((user, password)) = &target.login {
        put_str(&mut body, user.as_bytes())?;
        if let Some(password) = password {
            put_str(&mut body, password.as_bytes())?;
        }
    }
    packet(0x10, &body)
}

/// A `SUBSCRIBE` packet for `topic` at `QoS` 0.
fn subscribe(topic: &str) -> Result<Vec<u8>, Error> {
    let mut body = PACKET_ID.to_be_bytes().to_vec();
    put_str(&mut body, topic.as_bytes())?;
    body.push(0);
    packet(0x82, &body)
}

/// The most bytes of a client id that MQTT 3.1.1 makes every server accept
/// (MQTT-3.1.3-5); a server may refuse a longer one.
const MAX_ID_BYTES: usize = 23;

/// What every client id starts with.
const ID_PREFIX: &str = "valycheck";

/// The hex digits a client id ends with, and the bits of the mixed reading
/// they print, four per digit. [`ID_PREFIX`] plus that many digits must stay
/// within [`MAX_ID_BYTES`], which the next line checks: wider, and a
/// conforming broker refuses the connection.
const ID_HEX_DIGITS: usize = 12;
const ID_MASK: u64 = (1 << (4 * ID_HEX_DIGITS)) - 1;
const _: () = assert!(ID_PREFIX.len() + ID_HEX_DIGITS <= MAX_ID_BYTES);

/// The 64-bit golden-ratio constant (2^64 / φ), a well-known multiplier for
/// spreading consecutive integers over the whole range; here it keeps the
/// ids of successive runs apart.
const MIX: u64 = 0x9E37_79B9_7F4A_7C15;

/// A client id unique enough that two checks of one broker never share one,
/// which would make the broker drop the older connection: ASCII letters and
/// digits, no longer than [`MAX_ID_BYTES`].
fn client_id() -> String {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    // The reading's low 64 bits; the id keeps only the bits of [`ID_MASK`].
    let nanos = u64::try_from(nanos & u128::from(u64::MAX)).unwrap_or_default();
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let mixed = nanos ^ count.wrapping_mul(MIX) ^ u64::from(std::process::id());
    format!("{ID_PREFIX}{:0width$x}", mixed & ID_MASK, width = ID_HEX_DIGITS)
}

/// Appends `text` with its two-byte length.
fn put_str(out: &mut Vec<u8>, text: &[u8]) -> Result<(), Error> {
    let len = u16::try_from(text.len()).map_err(|_| Error::FieldTooLong)?;
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(text);
    Ok(())
}

/// A packet: the first header byte, the body's length and the body.
fn packet(first: u8, body: &[u8]) -> Result<Vec<u8>, Error> {
    if body.len() > MAX_PACKET {
        return Err(Error::PacketTooLarge);
    }
    let mut out = vec![first];
    let mut len = body.len();
    loop {
        let byte = u8::try_from(len & 0x7F).unwrap_or_default();
        len = len.checked_shr(7).unwrap_or_default();
        if len == 0 {
            out.push(byte);
            break;
        }
        out.push(byte | 0x80);
    }
    out.extend_from_slice(body);
    Ok(out)
}

async fn send<S: AsyncRead + AsyncWrite + Unpin>(
    conn: &mut BufReader<S>,
    what: &'static str,
    packet: &[u8],
) -> Result<(), Error> {
    let failed = |source| Error::Send { what, source };
    // Over TLS, a flush is what sends the last record.
    conn.get_mut().write_all(packet).await.map_err(failed)?;
    conn.get_mut().flush().await.map_err(failed)
}

/// Reads one packet: its first header byte (the type in the high nibble,
/// flags in the low one) and its body. `after` names the packet it
/// answers, for the reasons.
async fn read<S: AsyncRead + Unpin>(
    conn: &mut BufReader<S>,
    after: &'static str,
) -> Result<(u8, Vec<u8>), Error> {
    let failed = |source: io::Error| {
        if source.kind() == io::ErrorKind::UnexpectedEof {
            Error::Closed { after }
        } else {
            Error::Read { after, source }
        }
    };
    let first = conn.read_u8().await.map_err(failed)?;
    let mut len = 0_usize;
    let mut complete = false;
    for shift in [0, 7, 14, 21] {
        let byte = conn.read_u8().await.map_err(failed)?;
        len |= usize::from(byte & 0x7F).checked_shl(shift).unwrap_or_default();
        if byte & 0x80 == 0 {
            complete = true;
            break;
        }
    }
    if !complete {
        return Err(Error::MalformedLength);
    }
    if len > MAX_PACKET {
        return Err(Error::Oversized(len));
    }
    let mut body = vec![0; len];
    conn.read_exact(&mut body).await.map_err(failed)?;
    Ok((first, body))
}

#[cfg(test)]
mod tests {
    use proptest::{collection::vec, prelude::*};
    use tokio::{net::TcpListener, runtime, task::JoinHandle};
    use valycheck_core::{MqttSubscription, TlsPolicy};

    use super::*;
    use crate::{
        container::{Container, until_up},
        tests::reason,
        tls::tests::{fixture_expiry, serve_tls_once},
    };

    const PASSWORD: &str = "s3cret-pw";

    fn check(url: &str, topic: Option<&str>, contains: Option<&str>) -> MqttCheck {
        let mut check = MqttCheck::new(url.to_owned()).unwrap();
        check.subscription =
            MqttSubscription::from_parts(topic.map(str::to_owned), contains.map(str::to_owned))
                .unwrap();
        check.timeout = "300ms".parse().unwrap();
        check
    }

    const CONNACK_OK: &[u8] = &[0x20, 0x02, 0x00, 0x00];
    const SUBACK_OK: &[u8] = &[0x90, 0x03, 0x00, 0x01, 0x00];

    /// A `PUBLISH` of `payload` on `topic` at `QoS` 0.
    fn publish(topic: &str, payload: &str) -> Vec<u8> {
        let mut body = Vec::new();
        put_str(&mut body, topic.as_bytes()).unwrap();
        body.extend_from_slice(payload.as_bytes());
        packet(0x30, &body).unwrap()
    }

    /// A broker that answers each packet of one connection with the next of
    /// `replies` (an empty one says nothing), then reads until the client
    /// closes; the handle yields the packets it received.
    async fn broker(replies: Vec<Vec<u8>>) -> (String, JoinHandle<Vec<(u8, Vec<u8>)>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let handle = tokio::spawn(async move {
            let tcp = listener.accept().await.unwrap().0;
            answer(BufReader::new(tcp), replies).await
        });
        (addr, handle)
    }

    /// A [`broker`] behind TLS, with the self-signed certificate of
    /// [`serve_tls_once`]; the handle yields nothing when the handshake fails.
    async fn tls_broker(replies: Vec<Vec<u8>>) -> (String, JoinHandle<Vec<(u8, Vec<u8>)>>) {
        serve_tls_once(move |tls| answer(BufReader::new(tls), replies)).await
    }

    /// Answers each packet on `conn` with the next of `replies` until the
    /// client closes; yields the packets received.
    async fn answer<S: AsyncRead + AsyncWrite + Unpin>(
        mut conn: BufReader<S>,
        replies: Vec<Vec<u8>>,
    ) -> Vec<(u8, Vec<u8>)> {
        let mut received = Vec::new();
        let mut replies = replies.into_iter();
        while let Ok(packet) = read(&mut conn, "test").await {
            received.push(packet);
            if let Some(reply) = replies.next() {
                send(&mut conn, "test", &reply).await.unwrap();
            }
        }
        received
    }

    #[tokio::test]
    async fn mqtts_records_the_certificate_and_follows_the_tls_policy() {
        let reply = [SUBACK_OK, &publish("home/door", "online")].concat();
        let (addr, received) = tls_broker(vec![CONNACK_OK.to_vec(), reply]).await;
        let mut insecure = check(&format!("mqtts://{addr}"), Some("home/door"), Some("online"));
        insecure.tls = TlsPolicy::Insecure;
        let outcome = run(&insecure).await;
        assert_eq!(outcome.verdict, Verdict::Up, "{outcome:?}");
        assert!(outcome.latency.is_some());
        assert_eq!(outcome.cert_expires_at, Some(fixture_expiry()));
        let received = received.await.unwrap();
        assert_eq!(received.len(), 3, "{received:?}");
        assert_eq!(received[2], (0xE0, vec![]));

        let (addr, received) = tls_broker(vec![CONNACK_OK.to_vec()]).await;
        let outcome = run(&check(&format!("mqtts://{addr}"), None, None)).await;
        assert!(reason(&outcome).starts_with("TLS handshake failed: "), "{outcome:?}");
        assert_eq!(outcome.cert_expires_at, None);
        assert_eq!(received.await.unwrap(), Vec::new());
    }

    #[tokio::test]
    async fn mqtts_keeps_the_certificate_expiry_when_the_broker_refuses() {
        let (addr, _) = tls_broker(vec![vec![0x20, 0x02, 0x00, 0x05]]).await;
        let mut refused = check(&format!("mqtts://{addr}"), None, None);
        refused.tls = TlsPolicy::Insecure;
        let outcome = run(&refused).await;
        assert_eq!(reason(&outcome), "the broker refused the connection: not authorized");
        assert_eq!(outcome.latency, None);
        assert_eq!(outcome.cert_expires_at, Some(fixture_expiry()));
    }

    #[tokio::test]
    async fn plain_mqtt_records_no_certificate() {
        let (addr, _) = broker(vec![CONNACK_OK.to_vec()]).await;
        let outcome = run(&check(&format!("mqtt://{addr}"), None, None)).await;
        assert_eq!(outcome.verdict, Verdict::Up);
        assert_eq!(outcome.cert_expires_at, None);
    }

    #[tokio::test]
    async fn an_accepted_connection_is_up() {
        let (addr, received) = broker(vec![CONNACK_OK.to_vec()]).await;
        let outcome = run(&check(&format!("mqtt://{addr}"), None, None)).await;
        assert_eq!(outcome.verdict, Verdict::Up);
        assert!(outcome.latency.is_some());
        let received = received.await.unwrap();
        let (first, connect) = &received[0];
        assert_eq!(*first, 0x10);
        // "MQTT", level 4, a clean session, a keep-alive of 1s.
        assert_eq!(connect[..12], *b"\0\x04MQTT\x04\x02\0\x01\0\x15");
        let id = &connect[12..];
        assert!(id.starts_with(ID_PREFIX.as_bytes()), "{connect:?}");
        assert_eq!(id.len(), ID_PREFIX.len() + ID_HEX_DIGITS, "{connect:?}");
        assert!(id.len() <= MAX_ID_BYTES, "{connect:?}");
        assert!(id.iter().all(u8::is_ascii_alphanumeric), "{connect:?}");
        assert_eq!(received[1], (0xE0, vec![]));
    }

    #[tokio::test]
    async fn the_url_logs_in() {
        let (addr, received) = broker(vec![CONNACK_OK.to_vec()]).await;
        let outcome = run(&check(&format!("mqtt://app:p%40ss@{addr}"), None, None)).await;
        assert_eq!(outcome.verdict, Verdict::Up, "{outcome:?}");
        let connect = &received.await.unwrap()[0].1;
        assert_eq!(connect[7], 0xC2);
        assert!(connect.ends_with(b"\0\x03app\0\x04p@ss"), "{connect:?}");

        let (addr, received) = broker(vec![CONNACK_OK.to_vec()]).await;
        let outcome = run(&check(&format!("mqtt://app@{addr}"), None, None)).await;
        assert_eq!(outcome.verdict, Verdict::Up, "{outcome:?}");
        let connect = &received.await.unwrap()[0].1;
        assert_eq!(connect[7], 0x82);
        assert!(connect.ends_with(b"\0\x03app"), "{connect:?}");
    }

    #[tokio::test]
    async fn a_refused_connection_is_down() {
        let (addr, _) = broker(vec![vec![0x20, 0x02, 0x00, 0x05]]).await;
        let outcome = run(&check(&format!("mqtt://app:{PASSWORD}@{addr}"), None, None)).await;
        assert_eq!(reason(&outcome), "the broker refused the connection: not authorized");

        let (addr, _) = broker(vec![SUBACK_OK.to_vec()]).await;
        let outcome = run(&check(&format!("mqtt://{addr}"), None, None)).await;
        assert_eq!(reason(&outcome), "expected CONNACK, the broker sent packet type 9");
    }

    #[tokio::test]
    async fn a_message_on_the_topic_is_up() {
        let reply = [SUBACK_OK, &publish("home/door", "state: online")].concat();
        let (addr, received) = broker(vec![CONNACK_OK.to_vec(), reply]).await;
        let outcome = run(&check(&format!("mqtt://{addr}"), Some("home/+"), Some("online"))).await;
        assert_eq!(outcome.verdict, Verdict::Up);
        let received = received.await.unwrap();
        assert_eq!(received[1], (0x82, b"\0\x01\0\x06home/+\0".to_vec()));
        assert_eq!(received[2], (0xE0, vec![]));
    }

    #[tokio::test]
    async fn no_matching_message_is_down() {
        let reply = [SUBACK_OK, &publish("home/door", "offline")].concat();
        let (addr, _) = broker(vec![CONNACK_OK.to_vec(), reply]).await;
        let outcome = run(&check(&format!("mqtt://{addr}"), Some("home/#"), Some("online"))).await;
        assert_eq!(reason(&outcome), "no message on `home/#` containing `online` within 300ms");

        let (addr, _) = broker(vec![CONNACK_OK.to_vec(), SUBACK_OK.to_vec()]).await;
        let outcome = run(&check(&format!("mqtt://{addr}"), Some("home/door"), None)).await;
        assert_eq!(reason(&outcome), "no message on `home/door` within 300ms");

        let (addr, _) = broker(vec![CONNACK_OK.to_vec(), vec![0x90, 0x03, 0x00, 0x01, 0x80]]).await;
        let outcome = run(&check(&format!("mqtt://{addr}"), Some("home/door"), None)).await;
        assert_eq!(reason(&outcome), "the broker refused the subscription to `home/door`");
    }

    #[tokio::test]
    async fn a_silent_broker_times_out_and_a_closed_port_is_down() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let outcome = run(&check(&format!("mqtt://{addr}"), Some("t"), None)).await;
        assert_eq!(reason(&outcome), "timed out after 300ms");
        drop(listener);
        let outcome = run(&check(&format!("mqtt://{addr}"), None, None)).await;
        assert!(
            reason(&outcome).starts_with(&format!("connecting to {addr} failed")),
            "{outcome:?}"
        );
    }

    #[tokio::test]
    async fn a_broker_closing_the_connection_is_down() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let mut conn = BufReader::new(listener.accept().await.unwrap().0);
            read(&mut conn, "test").await.unwrap();
        });
        let outcome = run(&check(&format!("mqtt://{addr}"), None, None)).await;
        assert_eq!(reason(&outcome), "the broker closed the connection after CONNECT");
    }

    #[tokio::test]
    async fn a_broker_resetting_the_connection_is_down() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let tcp = listener.accept().await.unwrap().0;
            tcp.set_zero_linger().unwrap();
            let mut conn = BufReader::new(tcp);
            read(&mut conn, "test").await.unwrap();
        });
        let outcome = run(&check(&format!("mqtt://{addr}"), None, None)).await;
        let reason = reason(&outcome);
        assert!(reason.starts_with("reading the reply to CONNECT failed: "), "{reason}");
    }

    #[tokio::test]
    async fn a_packet_over_the_size_limit_is_down() {
        // A CONNACK of exactly the limit is read; one byte more is not.
        let at_limit = packet(0x20, &vec![0; MAX_PACKET]).unwrap();
        assert_eq!(at_limit[1..4], [0x80, 0x80, 0x40]);
        let (addr, _) = broker(vec![at_limit]).await;
        let outcome = run(&check(&format!("mqtt://{addr}"), None, None)).await;
        assert_eq!(outcome.verdict, Verdict::Up, "{outcome:?}");

        let (addr, _) = broker(vec![vec![0x20, 0x81, 0x80, 0x40]]).await; // MAX_PACKET + 1
        let outcome = run(&check(&format!("mqtt://{addr}"), None, None)).await;
        assert_eq!(reason(&outcome), "the broker sent a 1048577-byte packet, over the 1 MiB limit");
    }

    #[tokio::test]
    async fn malformed_and_short_packets_are_down() {
        let cases: [(Vec<Vec<u8>>, &str); 4] = [
            (vec![vec![0x20, 0x80, 0x80, 0x80, 0x80]], "the broker sent a malformed packet length"),
            (vec![vec![0x20, 0x01, 0x00]], "the broker sent a short CONNACK"),
            (
                vec![CONNACK_OK.to_vec(), vec![0x90, 0x02, 0x00, 0x01]],
                "the broker sent a short SUBACK",
            ),
            (
                vec![CONNACK_OK.to_vec(), [SUBACK_OK, &[0x30, 0x03, 0x00, 0x05, 0x61]].concat()],
                "the broker sent a malformed PUBLISH",
            ),
        ];
        for (replies, expected) in cases {
            let (addr, _) = broker(replies).await;
            let outcome = run(&check(&format!("mqtt://{addr}"), Some("home/door"), None)).await;
            assert_eq!(reason(&outcome), expected);
        }
    }

    #[test]
    fn payloads_skip_the_topic_and_any_packet_id() {
        assert_eq!(payload(0x30, b"\0\x01aon"), Some(&b"on"[..]));
        assert_eq!(payload(0x32, b"\0\x01a\0\x07on"), Some(&b"on"[..]));
        assert_eq!(payload(0x30, b"\0\x05a"), None);
    }

    proptest! {
        /// Up to 20 000 bytes, so one-, two- and three-byte remaining lengths
        /// all occur; what follows the packet is left to read.
        #[test]
        fn any_packet_round_trips(
            first in any::<u8>(),
            body in vec(any::<u8>(), 0..20_000),
            rest in vec(any::<u8>(), 0..8),
        ) {
            let bytes = [packet(first, &body).unwrap(), rest.clone()].concat();
            let rt = runtime::Builder::new_current_thread().build().unwrap();
            let (read_first, read_body, left) = rt.block_on(async {
                let mut conn = BufReader::new(bytes.as_slice());
                let (read_first, read_body) = read(&mut conn, "test").await.unwrap();
                let mut left = Vec::new();
                conn.read_to_end(&mut left).await.unwrap();
                (read_first, read_body, left)
            });
            prop_assert_eq!(read_first, first);
            prop_assert_eq!(read_body, body);
            prop_assert_eq!(left, rest);
        }

        /// A payload, when there is one, is the end of the body.
        #[test]
        fn any_publish_body_is_read_without_panicking(
            first in any::<u8>(),
            body in vec(any::<u8>(), 0..64),
        ) {
            if let Some(payload) = payload(first, &body) {
                prop_assert!(body.ends_with(payload));
            }
        }
    }

    #[test]
    fn packet_lengths_take_as_many_bytes_as_they_need() {
        assert_eq!(packet(0xE0, &[]).unwrap(), [0xE0, 0x00]);
        assert_eq!(packet(0x30, &[0; 127]).unwrap()[..2], [0x30, 0x7F]);
        assert_eq!(packet(0x30, &[0; 200]).unwrap()[..3], [0x30, 0xC8, 0x01]);
        assert_eq!(packet(0x30, &[0; 16_384]).unwrap()[..4], [0x30, 0x80, 0x80, 0x01]);
    }

    #[test]
    fn urls_parse_into_targets() {
        let plain = target("mqtt://broker").unwrap().endpoint;
        assert_eq!((plain.host.as_str(), plain.port, plain.tls), ("broker", DEFAULT_PORT, false));
        assert!(target("mqtt://broker").unwrap().login.is_none());
        let secure = target("mqtts://broker").unwrap().endpoint;
        assert_eq!((secure.port, secure.tls), (DEFAULT_TLS_PORT, true));
        assert_eq!(target("mqtts://broker:8884").unwrap().endpoint.port, 8884);
        let full = target("mqtt://:p%3Aw@[::1]:1884/").unwrap();
        assert_eq!((full.endpoint.host.as_str(), full.endpoint.port), ("::1", 1884));
        assert_eq!(full.login, Some((String::new(), Some("p:w".to_owned()))));
        for (url, error) in [
            ("mqtt:///x", "no host"),
            ("mqtt://broker/x", "it must not have a path"),
            ("mqtt://broker:99999", "invalid port number"),
            ("ws://broker", "the scheme must be mqtt or mqtts, not ws"),
        ] {
            assert_eq!(target(url).err().map(|e| e.to_string()).as_deref(), Some(error), "{url}");
        }
    }

    #[tokio::test]
    #[ignore = "starts a Mosquitto container: needs Docker (ops qa runs it)"]
    async fn mosquitto_container() {
        // A broker that requires a login, with a password file made at start.
        let setup = format!(
            "printf 'listener 1883\\nallow_anonymous false\\npassword_file /tmp/passwd\\n' > /tmp/conf \
             && mosquitto_passwd -c -b /tmp/passwd app {PASSWORD} \
             && chown mosquitto /tmp/passwd && chmod 0700 /tmp/passwd \
             && exec mosquitto -c /tmp/conf"
        );
        let Some(broker) =
            Container::start("eclipse-mosquitto:2", 1883, &[], &["sh", "-c", &setup])
        else {
            return;
        };
        let url = format!("mqtt://app:{PASSWORD}@{}", broker.addr);
        let with = |topic: Option<&str>, contains: Option<&str>| {
            let mut check = check(&url, topic, contains);
            check.timeout = "2s".parse().unwrap();
            check
        };
        let connect = with(None, None);
        let up = until_up(|| run(&connect)).await;
        assert!(up.latency.is_some());

        let denied = run(&check(&format!("mqtt://app:wrong@{}", broker.addr), None, None)).await;
        assert!(reason(&denied).starts_with("the broker refused the connection"), "{denied:?}");

        broker.exec(&[
            "mosquitto_pub",
            "-u",
            "app",
            "-P",
            PASSWORD,
            "-r",
            "-t",
            "valycheck/status",
            "-m",
            "online",
        ]);
        for (topic, contains) in
            [("valycheck/status", Some("online")), ("valycheck/+", None), ("#", Some("online"))]
        {
            let outcome = run(&with(Some(topic), contains)).await;
            assert_eq!(outcome.verdict, Verdict::Up, "{topic}: {outcome:?}");
        }
        let wrong = run(&with(Some("valycheck/status"), Some("offline"))).await;
        assert_eq!(
            reason(&wrong),
            "no message on `valycheck/status` containing `offline` within 2s"
        );
        let silent = run(&with(Some("valycheck/nothing"), None)).await;
        assert_eq!(reason(&silent), "no message on `valycheck/nothing` within 2s");
    }
}
