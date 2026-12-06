//! One test per check kind: a monitor per scenario (up, down, flapping,
//! slow, retries) against that kind's fixture, all in one running binary.

use crate::{
    fixtures::{self, ADDRESS, SLOW, SNMP_PREFIX},
    harness::{Sandbox, Valycheck, eventually, get, monitor, reason},
};

const UP: &[&str] = &["Up", "Up", "Up"];
const DOWN: &[&str] = &["Down", "Down"];
const TO_DOWN: &[(&str, &str)] = &[("Up", "Down")];
const FLAPPING: &[&str] = &["Up", "Down", "Up", "Down"];
const FLAPS: &[(&str, &str)] = &[("Up", "Down"), ("Down", "Up"), ("Up", "Down")];
/// Two retries, then down.
const RETRIES: &[&str] = &["Pending", "Pending", "Down", "Down"];
const RETRIED: &[(&str, &str)] = &[("Up", "Pending"), ("Pending", "Down")];

fn http(url: &str, assert: &str) -> String {
    format!("{{ http = {{ url = \"{url}\", timeout = \"5s\", assert = [{assert}] }} }}")
}

#[tokio::test(flavor = "multi_thread")]
async fn http_monitors() {
    let server = fixtures::http_server().await;
    let at = |path: &str| format!("http://{server}{path}");
    let config = [
        monitor("http-up", 0, &http(&at("/up"), "")),
        monitor("http-down", 0, &http(&at("/down"), "")),
        monitor("http-flapping", 0, &http(&at("/flap"), "")),
        monitor("http-slow", 0, &http(&at("/slow"), "{ response_time = { max = \"100ms\" } }")),
        monitor("http-retries", 2, &http(&at("/down"), "")),
    ]
    .concat();
    let mut app = Valycheck::start(Sandbox::new(&config), &[]).await;
    let store = app.store().await;

    let up = app.expect(&store, "http-up", UP, &[]).await;
    assert!(up[0].outcome.latency.is_some(), "{up:?}");
    let down = app.expect(&store, "http-down", DOWN, TO_DOWN).await;
    assert!(reason(&down[0]).contains("500"), "{down:?}");
    app.expect(&store, "http-flapping", FLAPPING, FLAPS).await;
    let slow = app.expect(&store, "http-slow", DOWN, TO_DOWN).await;
    assert!(reason(&slow[0]).contains("over the 100ms limit"), "{slow:?}");
    app.expect(&store, "http-retries", RETRIES, RETRIED).await;
    app.stop().await;
}

fn tcp(port: u16) -> String {
    format!("{{ tcp = {{ host = \"127.0.0.1\", port = {port} }} }}")
}

/// A TCP connect cannot be made slow short of the check's 10-second
/// timeout, so TCP has no slow scenario.
#[tokio::test(flavor = "multi_thread")]
async fn tcp_monitors() {
    let open = fixtures::open_port().await;
    let flapping = fixtures::open_port().await;
    let closed = fixtures::closed_port().await;
    let config = [
        monitor("tcp-up", 0, &tcp(open.local_addr().unwrap().port())),
        monitor("tcp-down", 0, &tcp(closed)),
        monitor("tcp-flapping", 0, &tcp(flapping.local_addr().unwrap().port())),
        monitor("tcp-retries", 2, &tcp(closed)),
    ]
    .concat();
    let mut app = Valycheck::start(Sandbox::new(&config), &[]).await;
    let store = app.store().await;
    let flapper = fixtures::flap_with_beats(store.clone(), "tcp-flapping", flapping);

    app.expect(&store, "tcp-up", UP, &[]).await;
    app.expect(&store, "tcp-down", DOWN, TO_DOWN).await;
    app.expect(&store, "tcp-flapping", FLAPPING, FLAPS).await;
    app.expect(&store, "tcp-retries", RETRIES, RETRIED).await;
    flapper.abort();
    app.stop().await;
}

fn dns(server: std::net::SocketAddr, name: &str) -> String {
    format!(
        "{{ dns = {{ name = \"{name}\", resolver = \"{server}\", expected = [\"{ADDRESS}\"] }} }}"
    )
}

/// A slow DNS answer within the check's timeout is up, and its latency
/// shows the wait.
#[tokio::test(flavor = "multi_thread")]
async fn dns_monitors() {
    let server = fixtures::dns_server().await;
    let config = [
        monitor("dns-up", 0, &dns(server, "up.test.")),
        monitor("dns-down", 0, &dns(server, "down.test.")),
        monitor("dns-flapping", 0, &dns(server, "flap.test.")),
        monitor("dns-slow", 0, &dns(server, "slow.test.")),
        monitor("dns-retries", 2, &dns(server, "down.test.")),
    ]
    .concat();
    let mut app = Valycheck::start(Sandbox::new(&config), &[]).await;
    let store = app.store().await;

    app.expect(&store, "dns-up", UP, &[]).await;
    let down = app.expect(&store, "dns-down", DOWN, TO_DOWN).await;
    assert!(reason(&down[0]).contains("down.test"), "{down:?}");
    app.expect(&store, "dns-flapping", FLAPPING, FLAPS).await;
    let slow = app.expect(&store, "dns-slow", UP, &[]).await;
    assert!(slow.iter().all(|beat| beat.outcome.latency >= Some(SLOW)), "{slow:?}");
    app.expect(&store, "dns-retries", RETRIES, RETRIED).await;
    app.stop().await;
}

/// Pings the loopback address. Ping has no fixture to make it fail, flap or
/// slow down on cue. Where the environment permits no ICMP socket, the
/// check is down with the capability error: there the ping path is verified
/// down to the stored beat, and the output says so.
#[tokio::test(flavor = "multi_thread")]
async fn ping_monitor() {
    let config = monitor("ping-up", 0, "{ ping = { host = \"127.0.0.1\" } }");
    let mut app = Valycheck::start(Sandbox::new(&config), &[]).await;
    let store = app.store().await;
    let first = eventually("a ping beat", async || {
        crate::harness::beats(&store, "ping-up").await.into_iter().next()
    })
    .await;
    let reason = reason(&first);
    if reason.starts_with("not permitted") {
        // The capability error, with how to fix it: not another failure.
        assert!(reason.contains("ping_group_range") && reason.contains("CAP_NET_RAW"), "{first:?}");
        eprintln!("no ICMP socket here: the ping path is verified down, not up: {reason}");
        app.expect(&store, "ping-up", DOWN, TO_DOWN).await;
    } else {
        app.expect(&store, "ping-up", UP, &[]).await;
    }
    app.stop().await;
}

fn push(token: &str, grace: Option<&str>) -> String {
    let grace = grace.map_or_else(String::new, |grace| format!(", grace = \"{grace}\""));
    format!("{{ push = {{ token = \"{token}\"{grace} }} }}")
}

const UP_TOKEN: &str = "up-0123456789abcdef";
const DOWN_TOKEN: &str = "down-0123456789abcdef";
const FLAP_TOKEN: &str = "flap-0123456789abcdef";

/// Push monitors through the real push endpoint. A push that does not come
/// in time is the push kind's slow case: the window (interval plus grace)
/// passes and the monitor is down.
#[tokio::test(flavor = "multi_thread")]
async fn push_monitors() {
    let config = [
        monitor("push-up", 0, &push(UP_TOKEN, None)),
        monitor("push-down", 0, &push(DOWN_TOKEN, None)),
        monitor("push-flapping", 0, &push(FLAP_TOKEN, Some("1s"))),
        monitor("push-late", 0, &push("late-0123456789abcdef", Some("500ms"))),
        monitor("push-retries", 2, &push("retries-0123456789abcdef", None)),
    ]
    .concat();
    let mut app = Valycheck::start(Sandbox::new(&config), &[]).await;
    let store = app.store().await;
    let pushers = [
        fixtures::pusher(app.addr, UP_TOKEN, |_| ""),
        fixtures::pusher(app.addr, DOWN_TOKEN, |_| "?status=down&msg=disk%20full"),
        fixtures::pusher(app.addr, FLAP_TOKEN, |n| {
            if n.is_multiple_of(2) { "" } else { "?status=down" }
        }),
    ];
    assert_eq!(get(app.addr, "/push/no-such-token", &[]).await.status, 404);

    app.expect(&store, "push-up", UP, &[]).await;
    let down = app.expect(&store, "push-down", DOWN, TO_DOWN).await;
    assert_eq!(reason(&down[0]), "disk full");
    app.expect(&store, "push-flapping", FLAPPING, FLAPS).await;
    let late = app.expect(&store, "push-late", DOWN, TO_DOWN).await;
    assert!(reason(&late[0]).starts_with("no push within"), "{late:?}");
    app.expect(&store, "push-retries", RETRIES, RETRIED).await;
    for pusher in pushers {
        pusher.abort();
    }
    app.stop().await;
}

fn redis(addr: impl std::fmt::Display, timeout: &str) -> String {
    format!("{{ redis = {{ url = \"redis://{addr}\", timeout = \"{timeout}\" }} }}")
}

fn rediss(addr: impl std::fmt::Display, tls: &str) -> String {
    format!("{{ redis = {{ url = \"rediss://{addr}\", tls = \"{tls}\", timeout = \"5s\" }} }}")
}

fn sql(kind: &str, port: u16) -> String {
    format!("{{ {kind} = {{ url = \"{kind}://valycheck:pw@127.0.0.1:{port}/app\" }} }}")
}

/// Redis against a fixture speaking just enough RESP, in plain text and over
/// TLS with a self-signed certificate. Postgres and MySQL need a real server
/// to be up, so here they only go down against a closed port; their
/// containers are tested in the checks crate.
#[tokio::test(flavor = "multi_thread")]
async fn database_monitors() {
    let up = fixtures::redis_server(fixtures::Redis::Up).await;
    let flapping = fixtures::redis_server(fixtures::Redis::Flapping).await;
    let slow = fixtures::redis_server(fixtures::Redis::Slow).await;
    let tls = fixtures::redis_tls_server().await;
    let closed = fixtures::closed_port().await;
    let config = [
        monitor("redis-up", 0, &redis(up, "5s")),
        monitor("rediss-up", 0, &rediss(tls, "insecure")),
        monitor("rediss-verified", 0, &rediss(tls, "verify")),
        monitor("redis-down", 0, &redis(format!("127.0.0.1:{closed}"), "5s")),
        monitor("redis-flapping", 0, &redis(flapping, "5s")),
        monitor("redis-slow", 0, &redis(slow, "100ms")),
        monitor("redis-retries", 2, &redis(format!("127.0.0.1:{closed}"), "5s")),
        monitor("postgres-down", 0, &sql("postgres", closed)),
        monitor("mysql-down", 0, &sql("mysql", closed)),
    ]
    .concat();
    let mut app = Valycheck::start(Sandbox::new(&config), &[]).await;
    let store = app.store().await;

    app.expect(&store, "redis-up", UP, &[]).await;
    let expiry: jiff::Timestamp = fixtures::SMTP_CERT_EXPIRY.parse().unwrap();
    let up = app.expect(&store, "rediss-up", UP, &[]).await;
    assert!(up.iter().all(|beat| beat.outcome.cert_expires_at == Some(expiry)), "{up:?}");
    let rejected = app.expect(&store, "rediss-verified", DOWN, TO_DOWN).await;
    assert!(reason(&rejected[0]).starts_with("TLS handshake failed"), "{rejected:?}");
    let down = app.expect(&store, "redis-down", DOWN, TO_DOWN).await;
    assert!(reason(&down[0]).contains("connecting to 127.0.0.1"), "{down:?}");
    let flaps = app.expect(&store, "redis-flapping", FLAPPING, FLAPS).await;
    assert!(reason(&flaps[1]).starts_with("PING failed: LOADING"), "{flaps:?}");
    let slow = app.expect(&store, "redis-slow", DOWN, TO_DOWN).await;
    assert_eq!(reason(&slow[0]), "timed out after 100ms");
    app.expect(&store, "redis-retries", RETRIES, RETRIED).await;
    for name in ["postgres-down", "mysql-down"] {
        let down = app.expect(&store, name, DOWN, TO_DOWN).await;
        assert!(reason(&down[0]).starts_with("connecting failed"), "{down:?}");
        assert!(!reason(&down[0]).contains("pw@"), "{down:?}");
    }
    app.stop().await;
}

fn docker(host: &str, container: &str) -> String {
    format!("{{ docker = {{ container = \"{container}\", host = \"{host}\" }} }}")
}

/// Docker monitors against a mock Docker Engine API on a Unix socket. A
/// slow answer within the check's timeout is up, and its latency shows the
/// wait.
#[tokio::test(flavor = "multi_thread")]
async fn docker_monitors() {
    let (_dir, host) = fixtures::docker_server();
    let config = [
        monitor("docker-up", 0, &docker(&host, "up")),
        monitor("docker-down", 0, &docker(&host, "down")),
        monitor("docker-flapping", 0, &docker(&host, "flap")),
        monitor("docker-slow", 0, &docker(&host, "slow")),
        monitor("docker-retries", 2, &docker(&host, "gone")),
    ]
    .concat();
    let mut app = Valycheck::start(Sandbox::new(&config), &[]).await;
    let store = app.store().await;

    app.expect(&store, "docker-up", UP, &[]).await;
    let down = app.expect(&store, "docker-down", DOWN, TO_DOWN).await;
    assert_eq!(reason(&down[0]), "container down is exited");
    app.expect(&store, "docker-flapping", FLAPPING, FLAPS).await;
    let slow = app.expect(&store, "docker-slow", UP, &[]).await;
    assert!(slow.iter().all(|beat| beat.outcome.latency >= Some(SLOW)), "{slow:?}");
    let retries = app.expect(&store, "docker-retries", RETRIES, RETRIED).await;
    assert!(reason(&retries[0]).starts_with("no container gone"), "{retries:?}");
    app.stop().await;
}

fn smtp(addr: &str, timeout: &str) -> String {
    let (host, port) = addr.rsplit_once(':').unwrap();
    format!(
        "{{ smtp = {{ host = \"{host}\", port = {port}, tls = \"none\", timeout = \"{timeout}\" }} }}"
    )
}

/// SMTP monitors against a plain-text fixture server; [`smtp_tls_monitors`]
/// covers TLS. A greeting slower than the timeout is down.
#[tokio::test(flavor = "multi_thread")]
async fn smtp_monitors() {
    let up = fixtures::smtp_server(fixtures::Smtp::Up).await.to_string();
    let down = fixtures::smtp_server(fixtures::Smtp::Down).await.to_string();
    let flapping = fixtures::smtp_server(fixtures::Smtp::Flapping).await.to_string();
    let slow = fixtures::smtp_server(fixtures::Smtp::Slow).await.to_string();
    let closed = format!("127.0.0.1:{}", fixtures::closed_port().await);
    let config = [
        monitor("smtp-up", 0, &smtp(&up, "5s")),
        monitor("smtp-down", 0, &smtp(&down, "5s")),
        monitor("smtp-flapping", 0, &smtp(&flapping, "5s")),
        monitor("smtp-slow", 0, &smtp(&slow, "100ms")),
        monitor("smtp-retries", 2, &smtp(&closed, "5s")),
    ]
    .concat();
    let mut app = Valycheck::start(Sandbox::new(&config), &[]).await;
    let store = app.store().await;

    let up = app.expect(&store, "smtp-up", UP, &[]).await;
    assert!(up[0].outcome.latency.is_some(), "{up:?}");
    let down = app.expect(&store, "smtp-down", DOWN, TO_DOWN).await;
    assert_eq!(reason(&down[0]), "unexpected greeting `554 5.3.2 fixture.test no service`");
    app.expect(&store, "smtp-flapping", FLAPPING, FLAPS).await;
    let slow = app.expect(&store, "smtp-slow", DOWN, TO_DOWN).await;
    assert_eq!(reason(&slow[0]), "timed out after 100ms");
    let retries = app.expect(&store, "smtp-retries", RETRIES, RETRIED).await;
    assert!(reason(&retries[0]).starts_with(&format!("connecting to {closed}")), "{retries:?}");
    app.stop().await;
}

fn smtp_tls(server: std::net::SocketAddr, tls: &str, min_cert_days: u16) -> String {
    let (host, port) = (server.ip(), server.port());
    format!(
        "{{ smtp = {{ host = \"{host}\", port = {port}, tls = \"{tls}\", certificate = \"insecure\", min_cert_days = {min_cert_days}, timeout = \"5s\" }} }}"
    )
}

/// SMTP over STARTTLS and over implicit TLS against a fixture with a
/// self-signed certificate: every beat records the certificate's expiry,
/// and a `min_cert_days` beyond it is down.
#[tokio::test(flavor = "multi_thread")]
async fn smtp_tls_monitors() {
    let starttls = fixtures::smtp_tls_server(false).await;
    let implicit = fixtures::smtp_tls_server(true).await;
    let config = [
        monitor("smtp-starttls", 0, &smtp_tls(starttls, "starttls", 14)),
        monitor("smtp-implicit", 0, &smtp_tls(implicit, "tls", 14)),
        monitor("smtp-expiring", 0, &smtp_tls(starttls, "starttls", 40_000)),
    ]
    .concat();
    let mut app = Valycheck::start(Sandbox::new(&config), &[]).await;
    let store = app.store().await;

    let expiry: jiff::Timestamp = fixtures::SMTP_CERT_EXPIRY.parse().unwrap();
    for name in ["smtp-starttls", "smtp-implicit"] {
        let up = app.expect(&store, name, UP, &[]).await;
        assert!(up.iter().all(|beat| beat.outcome.cert_expires_at == Some(expiry)), "{up:?}");
    }
    let down = app.expect(&store, "smtp-expiring", DOWN, TO_DOWN).await;
    assert_eq!(
        reason(&down[0]),
        "certificate expires at 2100-01-02T00:00:00Z, less than 40000 days away"
    );
    assert_eq!(down[0].outcome.cert_expires_at, Some(expiry));
    app.stop().await;
}

fn snmp(agent: std::net::SocketAddr, arc: u8) -> String {
    let (host, port) = (agent.ip(), agent.port());
    format!(
        "{{ snmp = {{ host = \"{host}\", port = {port}, oid = \"{SNMP_PREFIX}.{arc}\", expect = {{ value = 1 }} }} }}"
    )
}

/// SNMP monitors against a local v2c agent over UDP. A slow answer within
/// the check's timeout is up, and its latency shows the wait.
#[tokio::test(flavor = "multi_thread")]
async fn snmp_monitors() {
    let agent = fixtures::snmp_agent().await;
    let config = [
        monitor("snmp-up", 0, &snmp(agent, 1)),
        monitor("snmp-down", 0, &snmp(agent, 2)),
        monitor("snmp-flapping", 0, &snmp(agent, 3)),
        monitor("snmp-slow", 0, &snmp(agent, 4)),
        monitor("snmp-retries", 2, &snmp(agent, 9)),
    ]
    .concat();
    let mut app = Valycheck::start(Sandbox::new(&config), &[]).await;
    let store = app.store().await;

    app.expect(&store, "snmp-up", UP, &[]).await;
    let down = app.expect(&store, "snmp-down", DOWN, TO_DOWN).await;
    assert_eq!(reason(&down[0]), format!("{SNMP_PREFIX}.2 is 2, expected == 1"));
    app.expect(&store, "snmp-flapping", FLAPPING, FLAPS).await;
    let slow = app.expect(&store, "snmp-slow", UP, &[]).await;
    assert!(slow.iter().all(|beat| beat.outcome.latency >= Some(SLOW)), "{slow:?}");
    let retries = app.expect(&store, "snmp-retries", RETRIES, RETRIED).await;
    assert!(reason(&retries[0]).ends_with("failed: no such object"), "{retries:?}");
    app.stop().await;
}

fn mqtt(addr: impl std::fmt::Display, extra: &str) -> String {
    format!("{{ mqtt = {{ url = \"mqtt://{addr}\"{extra} }} }}")
}

/// MQTT monitors against a fixture broker speaking just enough MQTT 3.1.1.
/// The up monitor subscribes and waits for its message; the others connect
/// only.
#[tokio::test(flavor = "multi_thread")]
async fn mqtt_monitors() {
    let up = fixtures::mqtt_server(fixtures::Mqtt::Up).await;
    let flapping = fixtures::mqtt_server(fixtures::Mqtt::Flapping).await;
    let slow = fixtures::mqtt_server(fixtures::Mqtt::Slow).await;
    let closed = format!("127.0.0.1:{}", fixtures::closed_port().await);
    let topic = ", topic = \"home/+/state\", contains = \"online\", timeout = \"5s\"";
    let silent = ", topic = \"home/door\", contains = \"offline\", timeout = \"200ms\"";
    let config = [
        monitor("mqtt-up", 0, &mqtt(up, topic)),
        monitor("mqtt-down", 0, &mqtt(&closed, "")),
        monitor("mqtt-no-message", 0, &mqtt(up, silent)),
        monitor("mqtt-flapping", 0, &mqtt(flapping, "")),
        monitor("mqtt-slow", 0, &mqtt(slow, ", timeout = \"100ms\"")),
        monitor("mqtt-retries", 2, &mqtt(&closed, "")),
    ]
    .concat();
    let mut app = Valycheck::start(Sandbox::new(&config), &[]).await;
    let store = app.store().await;

    let up = app.expect(&store, "mqtt-up", UP, &[]).await;
    assert!(up[0].outcome.latency.is_some(), "{up:?}");
    let down = app.expect(&store, "mqtt-down", DOWN, TO_DOWN).await;
    assert!(reason(&down[0]).starts_with("connecting to 127.0.0.1"), "{down:?}");
    let silent = app.expect(&store, "mqtt-no-message", DOWN, TO_DOWN).await;
    assert_eq!(reason(&silent[0]), "no message on `home/door` containing `offline` within 200ms");
    let flaps = app.expect(&store, "mqtt-flapping", FLAPPING, FLAPS).await;
    assert_eq!(reason(&flaps[1]), "the broker refused the connection: server unavailable");
    let slow = app.expect(&store, "mqtt-slow", DOWN, TO_DOWN).await;
    assert_eq!(reason(&slow[0]), "timed out after 100ms");
    app.expect(&store, "mqtt-retries", RETRIES, RETRIED).await;
    app.stop().await;
}

/// MQTT over TLS against the fixture broker with a self-signed certificate:
/// accepted with `tls = "insecure"`, every beat recording the certificate's
/// expiry, and refused with the default `verify`.
#[tokio::test(flavor = "multi_thread")]
async fn mqtts_monitors() {
    let broker = fixtures::mqtts_server().await;
    let mqtts = |extra: &str| format!("{{ mqtt = {{ url = \"mqtts://{broker}\"{extra} }} }}");
    let topic = ", topic = \"home/+/state\", contains = \"online\", timeout = \"5s\"";
    let config = [
        monitor("mqtts-insecure", 0, &mqtts(&format!("{topic}, tls = \"insecure\""))),
        monitor("mqtts-verify", 0, &mqtts(topic)),
    ]
    .concat();
    let mut app = Valycheck::start(Sandbox::new(&config), &[]).await;
    let store = app.store().await;

    let expiry: jiff::Timestamp = fixtures::SMTP_CERT_EXPIRY.parse().unwrap();
    let up = app.expect(&store, "mqtts-insecure", UP, &[]).await;
    assert!(up.iter().all(|beat| beat.outcome.cert_expires_at == Some(expiry)), "{up:?}");
    let down = app.expect(&store, "mqtts-verify", DOWN, TO_DOWN).await;
    assert!(reason(&down[0]).starts_with("TLS handshake failed"), "{down:?}");
    app.stop().await;
}

fn websocket(server: std::net::SocketAddr, path: &str) -> String {
    format!(
        "{{ websocket = {{ url = \"ws://{server}{path}\", send = \"ping\", expect = \"ping\" }} }}"
    )
}

/// WebSocket monitors against an axum fixture that echoes. A slow upgrade
/// within the check's timeout is up, and its latency shows the wait.
#[tokio::test(flavor = "multi_thread")]
async fn websocket_monitors() {
    let server = fixtures::websocket_server().await;
    let config = [
        monitor("ws-up", 0, &websocket(server, "/up")),
        monitor("ws-down", 0, &websocket(server, "/down")),
        monitor("ws-flapping", 0, &websocket(server, "/flap")),
        monitor("ws-slow", 0, &websocket(server, "/slow")),
        monitor("ws-retries", 2, &websocket(server, "/down")),
    ]
    .concat();
    let mut app = Valycheck::start(Sandbox::new(&config), &[]).await;
    let store = app.store().await;

    app.expect(&store, "ws-up", UP, &[]).await;
    let down = app.expect(&store, "ws-down", DOWN, TO_DOWN).await;
    assert_eq!(
        reason(&down[0]),
        "the server answered 404 Not Found instead of switching protocols"
    );
    let flaps = app.expect(&store, "ws-flapping", FLAPPING, FLAPS).await;
    assert!(reason(&flaps[1]).contains("503"), "{flaps:?}");
    let slow = app.expect(&store, "ws-slow", UP, &[]).await;
    assert!(slow.iter().all(|beat| beat.outcome.latency >= Some(SLOW)), "{slow:?}");
    app.expect(&store, "ws-retries", RETRIES, RETRIED).await;
    app.stop().await;
}
