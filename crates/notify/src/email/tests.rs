use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpSocket, TcpStream};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use valycheck_core::{Health, Labels, Monitor, Transition};

use super::*;
use crate::dispatch::fake::SendHistory;
use crate::test_support::at;
use crate::{Alert, Clock, Dispatcher, GroupKey, NamedReceiver, RouteDef};

#[derive(Debug, Deserialize)]
struct File {
    smtp: Smtp,
    #[serde(default)]
    receiver: Vec<NamedReceiver>,
    #[serde(default)]
    route: Vec<RouteDef>,
}

fn smtp(host: &str, from: &str, extra: &str) -> Result<Smtp, String> {
    let toml = format!("[smtp]\nhost = \"{host}\"\nfrom = \"{from}\"\n{extra}");
    toml::from_str::<File>(&toml).map(|f| f.smtp).map_err(|e| e.to_string())
}

/// An `[smtp]` table for a plain-text server on `port` of localhost, with
/// `auth` added to it, one email receiver `mail` and `routes`.
fn config(port: u16, auth: &str, routes: &str) -> (Smtp, Alerting) {
    let toml = format!(
        "[smtp]\nhost = \"127.0.0.1\"\nport = {port}\ntls = \"none\"\n\
         from = \"valycheck <valycheck@example.com>\"\n{auth}\n\n\
         [[receiver]]\nname = \"mail\"\nemail = {{ to = [\"ops@example.com\", \"dev@example.com\"] }}\n\n\
         {routes}"
    );
    let file: File = toml::from_str(&toml).unwrap();
    (file.smtp, Alerting::new(file.receiver, file.route).unwrap())
}

fn monitor() -> Monitor {
    toml::from_str(
        "name = \"api\"\ninterval = \"30s\"\ncheck = { tcp = { host = \"api.internal\", port = 443 } }",
    )
    .unwrap()
}

fn notification(receiver: &str) -> Notification {
    Notification {
        receiver: receiver.to_owned(),
        group_key: GroupKey::from_stored("1:{monitor=\"api\"}".to_owned()),
        group_labels: Labels::from([("monitor".to_owned(), "api".to_owned())]),
        alerts: vec![Alert::firing(&monitor(), at(0))],
    }
}

/// What a client told the fake SMTP server: its commands, and the message
/// it sent after `DATA` (lines joined with `\n`).
#[derive(Debug, Default)]
struct Transcript {
    commands: Vec<String>,
    data: String,
}

/// A fake SMTP server on localhost that takes one connection, accepts any
/// login and records the transaction; it rejects every recipient when
/// `reject_rcpt`. Returns its port and the transcript once the client
/// leaves.
async fn fake_smtp(reject_rcpt: bool) -> (u16, JoinHandle<Transcript>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let task = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let (read, mut write) = stream.into_split();
        let mut lines = BufReader::new(read).lines();
        let mut transcript = Transcript::default();
        let mut reply = async |text: &[u8]| write.write_all(text).await.is_ok();
        if !reply(b"220 fake ESMTP\r\n").await {
            return transcript;
        }
        while let Ok(Some(line)) = lines.next_line().await {
            let text: &[u8] = match line.split(' ').next().unwrap_or_default() {
                "EHLO" => b"250-fake\r\n250 AUTH PLAIN\r\n",
                "AUTH" => b"235 2.7.0 accepted\r\n",
                "RCPT" if reject_rcpt => b"550 5.1.1 no such user\r\n",
                "DATA" => b"354 go ahead\r\n",
                "QUIT" => b"221 bye\r\n",
                _ => b"250 ok\r\n",
            };
            transcript.commands.push(line.clone());
            if !reply(text).await || line == "QUIT" {
                break;
            }
            if line == "DATA" {
                while let Ok(Some(data)) = lines.next_line().await {
                    if data == "." {
                        break;
                    }
                    transcript.data.push_str(&data);
                    transcript.data.push('\n');
                }
                if !reply(b"250 queued\r\n").await {
                    break;
                }
            }
        }
        transcript
    });
    (port, task)
}

async fn transcript(server: JoinHandle<Transcript>) -> Transcript {
    tokio::time::timeout(Duration::from_secs(10), server).await.unwrap().unwrap()
}

/// `text` with quoted-printable soft breaks and `=XX` escapes undone, as
/// lettre encodes the HTML part; other text passes through.
fn quoted_printable_decoded(text: &str) -> String {
    let mut out = Vec::new();
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        if byte != b'=' {
            out.push(byte);
            continue;
        }
        let rest: Vec<u8> = bytes.clone().take(2).collect();
        let hex = std::str::from_utf8(&rest).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
        match (rest.first(), hex) {
            (Some(b'\n'), _) => drop(bytes.next()),
            (_, Some(decoded)) if rest.len() == 2 => {
                out.push(decoded);
                bytes.nth(1);
            }
            _ => out.push(byte),
        }
    }
    String::from_utf8(out).unwrap()
}

#[tokio::test]
async fn a_server_that_never_answers_fails_the_send_at_the_deadline() {
    // Connections complete in the listen backlog; nothing ever answers them.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (smtp, alerting) = config(port, "timeout = \"200ms\"", "");
    let notifier = EmailNotifier::new(Mailer::new(&smtp).unwrap(), &alerting, "");
    let notification = notification("mail");
    let send = notifier.notify(&notification);
    let err = tokio::time::timeout(Duration::from_secs(10), send).await.unwrap().unwrap_err();
    assert_eq!(err, SendError::Timeout(format!("SMTP 127.0.0.1:{port}: timed out after 200ms")));
    drop(listener);
}

/// A port on localhost that nothing listens on for as long as the returned
/// pair of connected sockets lives, so every connection to it is refused at
/// once. The pair holds the port, which the kernel counts as in use: no other
/// process gets it as an ephemeral port or binds it. A port released by a
/// dropped listener, as these tests used, was free for any other process to
/// take before the connection.
async fn refused_port() -> (u16, (TcpStream, TcpStream)) {
    let socket = TcpSocket::new_v4().unwrap();
    // Set by default on Unix; with it another socket could share the port.
    socket.set_reuseaddr(false).unwrap();
    socket.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let listener = socket.listen(1).unwrap();
    let port = listener.local_addr().unwrap().port();
    let client = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let (server, _) = listener.accept().await.unwrap();
    (port, (client, server))
}

#[test]
fn smtp_tables_parse_with_defaults() {
    let plain = smtp("mail.example.com", "valycheck@example.com", "").unwrap();
    assert_eq!((plain.port, plain.tls, plain.auth), (587, SmtpTls::Starttls, None));
    assert_eq!(plain.timeout, DEFAULT_SMTP_TIMEOUT);
    let slow = smtp("mail.example.com", "a@b", "timeout = \"2m\"").unwrap();
    assert_eq!(slow.timeout, Duration::from_mins(2));
    assert_eq!(plain.from.email.to_string(), "valycheck@example.com");
    for (extra, port, tls) in [
        ("tls = \"tls\"", 465, SmtpTls::Tls),
        ("tls = \"none\"", 25, SmtpTls::None),
        ("tls = \"starttls\"\nport = 2525", 2525, SmtpTls::Starttls),
    ] {
        let parsed = smtp("mail.example.com", "a@b", extra).unwrap();
        assert_eq!((parsed.port, parsed.tls), (port, tls), "{extra}");
    }

    let inline = smtp("h", "a@b", "username = \"u\"\npassword = \"hunter2\"").unwrap();
    assert!(!format!("{inline:?}").contains("hunter2"), "{inline:?}");
    let auth = inline.auth.unwrap();
    assert_eq!(auth.password, Password::Inline(Secret::new("hunter2")));
    assert_eq!(format!("{:?}", auth.password), "Inline(<redacted>)");
    let env = smtp("h", "Valycheck <a@b>", "username = \"u\"\npassword_env = \"PW\"").unwrap();
    assert_eq!(env.auth.unwrap().password, Password::Env("PW".to_owned()));
    assert_eq!(env.from.name.as_deref(), Some("Valycheck"));
}

#[test]
fn bad_smtp_tables_are_rejected_with_a_useful_error() {
    for (host, from, extra, needle) in [
        (" ", "a@b", "", "invalid host"),
        ("h", "nope", "", "`from` `nope` is not an email address"),
        ("h", "a@b", "username = \"u\"", "needs `password` or `password_env`"),
        ("h", "a@b", "password = \"p\"", "needs a `username`"),
        ("h", "a@b", "username = \"u\"\npassword = \"p\"\npassword_env = \"P\"", "not both"),
        ("h", "a@b", "username = \"u\"\npassword_env = \" \"", "must not be blank"),
        ("h", "a@b", "tls = \"ssl\"", "unknown variant `ssl`"),
        ("h", "a@b", "pass = \"p\"", "unknown field `pass`"),
        ("h", "a@b", "timeout = \"0s\"", "greater than zero"),
    ] {
        let err = smtp(host, from, extra).unwrap_err();
        assert!(err.contains(needle), "{extra}: {err}");
    }
}

#[test]
fn a_login_without_tls_is_refused_unless_the_relay_is_local() {
    for login in ["username = \"u\"\npassword = \"p\"", "username = \"u\"\npassword_env = \"PW\""] {
        let extra = format!("tls = \"none\"\n{login}");
        let err = smtp("mail.example.com", "a@b", &extra).unwrap_err();
        assert!(
            err.contains("`tls = \"none\"` with `username` would send the password in clear text")
                && err.contains("`mail.example.com`"),
            "{err}"
        );
        for local in ["localhost", "LOCALHOST", "127.0.0.1", "127.1.2.3", "::1", "[::1]"] {
            let parsed = smtp(local, "a@b", &extra).unwrap();
            assert_eq!((parsed.tls, parsed.auth.is_some()), (SmtpTls::None, true), "{local}");
        }
        // Not loopback, however close the name.
        for remote in ["10.0.0.1", "localhost.example.com", "::2"] {
            assert!(smtp(remote, "a@b", &extra).is_err(), "{remote}");
        }
        // With TLS, a remote login is fine.
        smtp("mail.example.com", "a@b", login).unwrap();
    }
    // Without a login, plain text to a remote relay stays allowed.
    smtp("mail.example.com", "a@b", "tls = \"none\"").unwrap();
}

#[test]
fn the_password_comes_from_the_environment_when_the_mailer_is_built() {
    let with_env = smtp("mail.example.com", "a@b", "username = \"u\"\npassword_env = \"PW\"");
    let with_env = with_env.unwrap();
    let err = Mailer::with_env(&with_env, |_| None).unwrap_err().to_string();
    assert!(err.contains("environment variable `PW` (password_env) is not set"), "{err}");
    Mailer::with_env(&with_env, |name| (name == "PW").then(|| "s3cret".to_owned())).unwrap();
    // TLS modes build their verifier up front.
    for tls in ["starttls", "tls"] {
        let tls = smtp("mail.example.com", "a@b", &format!("tls = \"{tls}\"")).unwrap();
        Mailer::new(&tls).unwrap();
    }
}

#[test]
fn a_tls_error_appears_once_in_the_chain() {
    // lettre's error type has no public constructor; a malformed SMTP URL
    // is the simplest way to get one.
    let Err(lettre) = AsyncSmtpTransport::<Tokio1Executor>::from_url("not a url") else {
        panic!("a malformed SMTP URL should be refused");
    };
    let cause = lettre.to_string();
    let err = MailerError::Tls(lettre);
    let printed = crate::error::chain(&err);
    assert_eq!(printed.matches(cause.as_str()).count(), 1, "{printed}");
}

#[tokio::test]
async fn sends_text_and_html_to_every_recipient() {
    let (port, server) = fake_smtp(false).await;
    let (smtp, alerting) = config(port, "username = \"valycheck\"\npassword_env = \"PW\"", "");
    let mailer = Mailer::with_env(&smtp, |name| (name == "PW").then(|| "s3cret".to_owned()));
    let notifier = EmailNotifier::new(mailer.unwrap(), &alerting, "https://up.example.com");
    let notification = notification("mail");
    notifier.notify(&notification).await.unwrap();

    let transcript = transcript(server).await;
    let Some(Receiver::Email(receiver)) = alerting.receiver("mail") else { panic!("no receiver") };
    let expected = receiver.render(&Context::new(&notification, "https://up.example.com")).unwrap();
    // AUTH PLAIN carries base64("\0valycheck\0s3cret").
    assert!(
        transcript.commands.contains(&"AUTH PLAIN AHZhbHljaGVjawBzM2NyZXQ=".to_owned()),
        "{transcript:?}"
    );
    let envelope: Vec<&str> = transcript
        .commands
        .iter()
        .map(String::as_str)
        .filter(|c| c.starts_with("MAIL") || c.starts_with("RCPT"))
        .collect();
    assert_eq!(
        envelope,
        [
            "MAIL FROM:<valycheck@example.com>",
            "RCPT TO:<ops@example.com>",
            "RCPT TO:<dev@example.com>"
        ]
    );
    let data = &quoted_printable_decoded(&transcript.data);
    assert_eq!(expected.subject, "[FIRING:1] api");
    assert!(data.contains("Subject: [FIRING:1] api\n"), "{data}");
    assert!(data.contains("Content-Type: multipart/alternative"), "{data}");
    assert!(data.contains("Content-Type: text/plain"), "{data}");
    assert!(data.contains("Content-Type: text/html"), "{data}");
    for line in expected.body.lines().chain(expected.html.lines()).filter(|l| !l.is_empty()) {
        assert!(data.contains(line), "missing {line:?} in {data}");
    }
}

#[tokio::test]
async fn a_rejected_recipient_fails_the_send() {
    let (port, server) = fake_smtp(true).await;
    let (smtp, alerting) = config(port, "", "");
    let notifier = EmailNotifier::new(Mailer::new(&smtp).unwrap(), &alerting, "");
    let err = notifier.notify(&notification("mail")).await.unwrap_err();
    let SendError::Rejected { message, transient: false } = &err else { panic!("{err:?}") };
    assert!(message.contains("permanent error (550)") && message.contains("no such user"), "{err}");
    assert_eq!(transcript(server).await.data, "");
}

#[tokio::test]
async fn a_refused_connection_fails_the_send() {
    let (port, _held) = refused_port().await;
    let (smtp, alerting) = config(port, "", "");
    let notifier = EmailNotifier::new(Mailer::new(&smtp).unwrap(), &alerting, "");
    // Refused at once: it never waits for the SMTP timeout.
    let fired = notification("mail");
    let send = notifier.notify(&fired);
    let err = tokio::time::timeout(Duration::from_secs(10), send).await.unwrap().unwrap_err();
    let SendError::Transport(message) = &err else { panic!("{err:?}") };
    assert!(message.starts_with(&format!("SMTP 127.0.0.1:{port}: Connection error")), "{err}");
    assert!(err.is_transient());
    let err = notifier.notify(&notification("hook")).await.unwrap_err();
    assert_eq!(err, SendError::UnknownReceiver("hook".to_owned()));
    // Refused to the end: the port was never free for another process to take.
    let again = TcpStream::connect(("127.0.0.1", port)).await.unwrap_err();
    assert_eq!(again.kind(), std::io::ErrorKind::ConnectionRefused);
}

#[tokio::test]
async fn a_connection_error_is_recorded_in_the_send_history() {
    let (port, _held) = refused_port().await;
    let (smtp, alerting) = config(port, "", "[[route]]\nreceiver = \"mail\"\ngroup_wait = \"1s\"");
    let notifier = EmailNotifier::new(Mailer::new(&smtp).unwrap(), &alerting, "");
    let history = Arc::new(SendHistory::default());
    let cancel = CancellationToken::new();
    let (dispatcher, handle) = Dispatcher::new(
        alerting.routes().clone(),
        history.clone(),
        notifier,
        Clock::system(),
        cancel.clone(),
    );
    let task = tokio::spawn(dispatcher.run());
    let down = Transition { from: Health::Up, to: Health::Down, at: Timestamp::now() };
    handle.transition(&monitor(), down).await.unwrap();

    let send = history.first().await;
    cancel.cancel();
    task.await.unwrap();
    assert_eq!(send.receiver, "mail");
    let error = send.error.unwrap();
    assert!(error.starts_with(&format!("SMTP 127.0.0.1:{port}: Connection error")), "{error}");
}
