//! Alerting end to end: a monitor going down and coming back notifies a
//! webhook and an email receiver once each way, and a SIGHUP reroutes alerts
//! without a restart.

use std::{
    net::SocketAddr,
    sync::{Arc, Mutex},
};

use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
};

use crate::{
    fixtures,
    harness::{Sandbox, Valycheck, eventually, get},
};

/// What a fixture received, shared with the test.
type Inbox<T> = Arc<Mutex<Vec<T>>>;

/// A POST a webhook fixture received: the path and the body, whitespace
/// removed so JSON compares the same however it is laid out.
#[derive(Debug, Clone)]
struct Post {
    path: String,
    body: String,
}

impl Post {
    fn status(&self) -> &'static str {
        if self.body.contains(r#""status":"firing""#) { "firing" } else { "resolved" }
    }
}

/// An HTTP server that records every request and answers 200.
async fn webhook_server() -> (SocketAddr, Inbox<Post>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let posts: Inbox<Post> = Arc::default();
    let inbox = Arc::clone(&posts);
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            tokio::spawn(record_post(stream, Arc::clone(&inbox)));
        }
    });
    (addr, posts)
}

async fn record_post(stream: TcpStream, posts: Inbox<Post>) {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).await.unwrap();
    let path = line.split_whitespace().nth(1).unwrap_or_default().to_owned();
    let mut length = 0;
    loop {
        line.clear();
        reader.read_line(&mut line).await.unwrap();
        if line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().unwrap();
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).await.unwrap();
    let body: String = String::from_utf8(body).unwrap().split_whitespace().collect();
    posts.lock().unwrap().push(Post { path, body });
    let response = "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    let _ = reader.into_inner().write_all(response.as_bytes()).await;
}

/// A mail an SMTP fixture received.
#[derive(Debug, Clone)]
struct Mail {
    recipients: Vec<String>,
    data: String,
}

impl Mail {
    fn subject(&self) -> &str {
        self.data.lines().find_map(|line| line.strip_prefix("Subject: ")).unwrap_or_default()
    }
}

/// A plain-text SMTP server that takes every mail.
async fn smtp_server() -> (u16, Inbox<Mail>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let mails: Inbox<Mail> = Arc::default();
    let inbox = Arc::clone(&mails);
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            tokio::spawn(smtp_session(stream, Arc::clone(&inbox)));
        }
    });
    (port, mails)
}

async fn smtp_session(stream: TcpStream, mails: Inbox<Mail>) {
    let (read, mut write) = stream.into_split();
    let mut lines = BufReader::new(read).lines();
    write.write_all(b"220 fixture ESMTP\r\n").await.unwrap();
    let mut recipients = Vec::new();
    while let Ok(Some(line)) = lines.next_line().await {
        let command = line.to_ascii_uppercase();
        let reply: &[u8] = if command.starts_with("EHLO") || command.starts_with("HELO") {
            b"250 fixture\r\n"
        } else if let Some((_, to)) =
            line.split_once(':').filter(|_| command.starts_with("RCPT TO:"))
        {
            recipients.push(to.trim().to_owned());
            b"250 OK\r\n"
        } else if command == "DATA" {
            write.write_all(b"354 go ahead\r\n").await.unwrap();
            let mut data = String::new();
            while let Ok(Some(line)) = lines.next_line().await {
                if line == "." {
                    break;
                }
                data.push_str(&line);
                data.push('\n');
            }
            let recipients = std::mem::take(&mut recipients);
            mails.lock().unwrap().push(Mail { recipients, data });
            b"250 OK\r\n"
        } else if command == "QUIT" {
            let _ = write.write_all(b"221 bye\r\n").await;
            return;
        } else {
            b"250 OK\r\n"
        };
        write.write_all(reply).await.unwrap();
    }
}

/// A TCP monitor on `port`, checked every second, down at its first
/// failure.
fn tcp_monitor(port: u16) -> String {
    format!(
        "[[monitor]]\nname = \"api\"\ninterval = \"1s\"\n\
         check = {{ tcp = {{ host = \"127.0.0.1\", port = {port} }} }}\n\n"
    )
}

/// A route to `receiver` that notifies within a second.
fn route(receiver: &str, continues: bool) -> String {
    format!(
        "[[route]]\nreceiver = \"{receiver}\"\ngroup_wait = \"1s\"\ngroup_interval = \"1s\"\n\
         continue = {continues}\n\n"
    )
}

/// A webhook receiver posting to `path` on `hooks`.
fn webhook(name: &str, hooks: SocketAddr, path: &str) -> String {
    format!("[[receiver]]\nname = \"{name}\"\nwebhook = {{ url = \"http://{hooks}{path}\" }}\n\n")
}

/// The first `n` items of `inbox`, once it has that many.
async fn received<T: Clone>(what: &str, inbox: &Inbox<T>, n: usize) -> Vec<T> {
    eventually(what, async || {
        let items = inbox.lock().unwrap().clone();
        (items.len() >= n).then_some(items)
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_monitor_down_and_back_notifies_each_receiver_once_each_way() {
    let (hooks, posts) = webhook_server().await;
    let (smtp_port, mails) = smtp_server().await;
    let port = fixtures::closed_port().await;
    let config = format!(
        "{}[smtp]\nhost = \"127.0.0.1\"\nport = {smtp_port}\ntls = \"none\"\n\
         from = \"valycheck@example.com\"\n\n\
         [[receiver]]\nname = \"mail\"\nemail = {{ to = [\"oncall@example.com\"] }}\n\n\
         {}{}{}",
        tcp_monitor(port),
        webhook("hook", hooks, "/hook"),
        route("mail", true),
        route("hook", false),
    );
    let mut app = Valycheck::start(Sandbox::new(&config), &[]).await;

    // Down: one firing notification each.
    let [post] = <[Post; 1]>::try_from(received("a webhook post", &posts, 1).await).unwrap();
    assert_eq!((post.path.as_str(), post.status()), ("/hook", "firing"), "{post:?}");
    assert!(post.body.contains(r#""monitor":"api""#), "{post:?}");
    let [mail] = <[Mail; 1]>::try_from(received("an email", &mails, 1).await).unwrap();
    assert_eq!(mail.recipients, ["<oncall@example.com>"]);
    assert!(mail.subject().starts_with("[FIRING:1]"), "{mail:?}");

    // Back up: one resolved notification each, and nothing more.
    let _open = TcpListener::bind(("127.0.0.1", port)).await.unwrap();
    let posts = received("a second webhook post", &posts, 2).await;
    assert_eq!(posts[1].status(), "resolved", "{posts:?}");
    let mails = received("a second email", &mails, 2).await;
    assert!(mails[1].subject().starts_with("[RESOLVED]"), "{mails:?}");

    let metrics = get(app.addr, "/metrics", &[]).await.body;
    for receiver in ["hook", "mail"] {
        let line = format!(
            "valycheck_notifications_total{{receiver=\"{receiver}\",result=\"success\"}} 2"
        );
        assert!(metrics.contains(&line), "no {line} in:\n{metrics}");
    }
    app.stop().await;
    assert_eq!(posts.len(), 2, "{posts:?}");
    assert_eq!(mails.len(), 2, "{mails:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn sighup_reroutes_alerts_without_a_restart() {
    let (hooks, posts) = webhook_server().await;
    let port = fixtures::closed_port().await;
    let receivers =
        format!("{}{}", webhook("first", hooks, "/first"), webhook("second", hooks, "/second"));
    let config = |to: &str| format!("{}{receivers}{}", tcp_monitor(port), route(to, false));
    let mut app = Valycheck::start(Sandbox::new(&config("first")), &[]).await;
    let firing = received("a post to the first receiver", &posts, 1).await;
    assert_eq!((firing[0].path.as_str(), firing[0].status()), ("/first", "firing"));

    app.sandbox().write_config(&config("second"));
    app.signal("HUP");
    // The open alert is regrouped: the second receiver hears it fire...
    let rerouted = received("a post to the second receiver", &posts, 2).await;
    assert_eq!((rerouted[1].path.as_str(), rerouted[1].status()), ("/second", "firing"));
    // ...and resolve; the first hears nothing more.
    let _open = TcpListener::bind(("127.0.0.1", port)).await.unwrap();
    let resolved = received("a resolved post", &posts, 3).await;
    assert_eq!((resolved[2].path.as_str(), resolved[2].status()), ("/second", "resolved"));
    app.stop().await;
    assert_eq!(posts.lock().unwrap().len(), 3, "{:?}", posts.lock().unwrap());
}
