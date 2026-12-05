//! The dashboard driven the way a browser drives it: plain HTML forms and
//! htmx requests over HTTP, with the session cookie carried along, against
//! the real binary watching a local HTTP fixture.

use std::net::SocketAddr;

use valycheck_core::{Health, MonitorId};

use crate::{
    fixtures,
    harness::{Response, Sandbox, Valycheck, beats, eventually, request},
};

const ADMIN: &str = "admin";
const PASSWORD: &str = "correct horse battery";
const NAME: &str = "smoke-web";

/// A client that keeps the session cookie, like a browser, and sends what
/// the CSRF check expects: `Origin` on form posts, `HX-Request` on htmx ones.
struct Browser {
    addr: SocketAddr,
    origin: String,
    cookie: Option<String>,
}

impl Browser {
    fn new(addr: SocketAddr) -> Self {
        Self { addr, origin: format!("http://{addr}"), cookie: None }
    }

    /// Sends a request with the cookie, and keeps the one the answer sets.
    async fn send(
        &mut self,
        method: &str,
        path: &str,
        extra: &[(&str, &str)],
        body: &str,
    ) -> Response {
        let mut headers = extra.to_vec();
        if let Some(cookie) = &self.cookie {
            headers.push(("Cookie", cookie));
        }
        let response = request(self.addr, method, path, &headers, body).await;
        if let Some(set) = response.header("set-cookie") {
            let removed = set.to_ascii_lowercase().contains("max-age=0");
            self.cookie = (!removed).then(|| set.split(';').next().unwrap().to_owned());
        }
        response
    }

    async fn get(&mut self, path: &str) -> Response {
        self.send("GET", path, &[], "").await
    }

    /// A form post, as a browser submits a page's form.
    async fn submit(&mut self, path: &str, form: &[(&str, &str)]) -> Response {
        let origin = self.origin.clone();
        let headers = [("Origin", origin.as_str()), ("Content-Type", FORM)];
        self.send("POST", path, &headers, &encode(form)).await
    }

    /// A post made by htmx (`hx-post`).
    async fn htmx(&mut self, path: &str) -> Response {
        self.send("POST", path, &[("HX-Request", "true"), ("Content-Type", FORM)], "").await
    }
}

const FORM: &str = "application/x-www-form-urlencoded";

/// `form` as `application/x-www-form-urlencoded`.
fn encode(form: &[(&str, &str)]) -> String {
    let escape = |text: &str| {
        text.bytes()
            .map(|byte| match byte {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                    char::from(byte).to_string()
                }
                b' ' => "+".to_owned(),
                _ => format!("%{byte:02X}"),
            })
            .collect::<String>()
    };
    form.iter().map(|(k, v)| format!("{}={}", escape(k), escape(v))).collect::<Vec<_>>().join("&")
}

/// Asserts a `303` to `to` and returns the response.
#[track_caller]
fn assert_redirect(response: &Response, to: &str) {
    assert_eq!(response.status, 303, "{response:?}");
    assert_eq!(response.header("location"), Some(to), "{response:?}");
}

/// The status pill's text in the list row of the monitor called `name`.
fn list_status(list: &str, name: &str) -> Option<String> {
    let row = list.split("<tr ").find(|row| row.contains(&format!(">{name}</a>")))?;
    pill_text(row)
}

/// The text of the first status pill in `html`.
fn pill_text(html: &str) -> Option<String> {
    let pill = html.split("class=\"badge badge-").nth(1)?;
    let text = pill.split_once('>')?.1.split_once('<')?.0;
    Some(text.to_owned())
}

/// Waits until the list and the detail page both show the monitor as `want`.
async fn wait_for_status(browser: &mut Browser, path: &str, want: &str) {
    eventually(&format!("{NAME} to show {want}"), async || {
        let list = browser.get("/").await;
        assert_eq!(list.status, 200, "{list:?}");
        let detail = browser.get(path).await;
        assert_eq!(detail.status, 200, "{detail:?}");
        let status = detail.body.split("id=\"status\"").nth(1).and_then(pill_text);
        (list_status(&list.body, NAME).as_deref() == Some(want) && status.as_deref() == Some(want))
            .then_some(())
    })
    .await;
}

/// Sets up the admin on the first run, then logs out and in again.
async fn first_run_and_login(browser: &mut Browser) {
    assert_redirect(&browser.get("/").await, "/login");
    assert_redirect(&browser.get("/login").await, "/setup");
    let setup = browser.get("/setup").await;
    for field in ["username", "password", "confirm"] {
        assert!(setup.body.contains(&format!("name=\"{field}\"")), "{field}: {}", setup.body);
    }
    let form = [("username", ADMIN), ("password", PASSWORD), ("confirm", PASSWORD)];
    assert_redirect(&browser.submit("/setup", &form).await, "/");
    assert_eq!(browser.get("/").await.status, 200);
    assert_eq!(browser.get("/setup").await.status, 404, "setup is gone once done");

    assert_redirect(&browser.submit("/logout", &[]).await, "/login");
    assert_redirect(&browser.get("/").await, "/login");
    let wrong = [("username", ADMIN), ("password", "not the password")];
    assert_eq!(browser.submit("/login", &wrong).await.status, 401);
    let right = [("username", ADMIN), ("password", PASSWORD)];
    assert_redirect(&browser.submit("/login", &right).await, "/");
    let list = browser.get("/").await;
    assert_eq!(list.status, 200, "{list:?}");
    assert!(list.body.contains("No monitors yet."), "{}", list.body);
}

/// Fills in the new monitor form for an HTTP check of `url` and submits
/// it; returns the monitor's path.
async fn create_monitor(browser: &mut Browser, url: &str) -> String {
    let page = browser.get("/monitors/new").await;
    assert_eq!(page.status, 200, "{page:?}");
    let form = [
        ("kind", "http"),
        ("name", NAME),
        ("interval", "1s"),
        ("retries", "0"),
        ("labels", ""),
        ("url", url),
        ("method", "GET"),
        ("headers", ""),
        ("timeout", "5s"),
        ("tls", "verify"),
        ("assert_kind", "status"),
        ("assert_pointer", ""),
        ("assert_op", "eq"),
        ("assert_value", "2xx"),
    ];
    for (field, _) in form {
        assert!(page.body.contains(&format!("name=\"{field}\"")), "no {field} on the form");
    }
    let created = browser.submit("/monitors/new", &form).await;
    assert_eq!(created.status, 303, "{created:?}");
    let edit = created.header("location").unwrap().to_owned();
    let path = edit.strip_suffix("/edit").expect("a redirect to the edit page").to_owned();
    assert!(path.starts_with("/monitors/ui-"), "{path}");
    path
}

#[tokio::test(flavor = "multi_thread")]
async fn an_admin_manages_a_monitor_from_the_dashboard() {
    let fixture = fixtures::http_server().await;
    let mut app = Valycheck::start(Sandbox::new(""), &[("VALYCHECK_SECURE_COOKIE", "false")]).await;
    let mut browser = Browser::new(app.addr);
    first_run_and_login(&mut browser).await;

    let path = create_monitor(&mut browser, &format!("http://{fixture}/up")).await;
    let id = MonitorId::new(path.trim_start_matches("/monitors/"));
    wait_for_status(&mut browser, &path, "Up").await;

    // A post from neither a valycheck page nor htmx is refused.
    let forged = request(app.addr, "POST", &format!("{path}/pause"), &[], "").await;
    assert_eq!(forged.status, 403, "{forged:?}");

    assert_redirect(&browser.submit(&format!("{path}/pause"), &[]).await, &format!("{path}/edit"));
    wait_for_status(&mut browser, &path, "Paused").await;
    let edit = browser.get(&format!("{path}/edit")).await;
    assert!(edit.body.contains(&format!("action=\"{path}/resume\"")), "{}", edit.body);

    let store = app.store().await;
    let before = beats(&store, id.as_str()).await.len();
    assert_redirect(&browser.submit(&format!("{path}/resume"), &[]).await, &format!("{path}/edit"));
    wait_for_status(&mut browser, &path, "Up").await;
    eventually("a beat after resuming", async || {
        (beats(&store, id.as_str()).await.len() > before).then_some(())
    })
    .await;
    assert_eq!(store.state(&id).await.unwrap(), Some(Health::Up));

    // The delete button posts through htmx, which follows `HX-Redirect`.
    let deleted = browser.htmx(&format!("{path}/delete")).await;
    assert_eq!(deleted.status, 200, "{deleted:?}");
    assert_eq!(deleted.header("hx-redirect"), Some("/"), "{deleted:?}");
    let list = browser.get("/").await;
    assert!(!list.body.contains(NAME), "{}", list.body);
    assert_eq!(browser.get(&path).await.status, 404);
    assert_eq!(store.monitor(&id).await.unwrap(), None);
    assert_eq!(beats(&store, id.as_str()).await.len(), 0);
    app.stop().await;
}
