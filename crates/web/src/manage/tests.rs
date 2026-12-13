use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use argon2::password_hash::PasswordHasher;
use argon2::{Algorithm, Argon2, Params, Version};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use tempfile::TempDir;
use tower::ServiceExt;
use valycheck_core::{Check, Health, Monitor, MonitorId, Source};
use valycheck_store::{Admin, Store};

use crate::test_support::{capture_logs, state};
use crate::{ControlFuture, MonitorControl, SchedulerStopped, router};

const HOST: &str = "valycheck.test";
const ORIGIN: &str = "http://valycheck.test";
const PASSWORD: &str = "correct horse battery";
const BASE_URL: &str = "https://status.example.com/";

/// A scheduler call the handlers made.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    Add(MonitorId),
    Restart(MonitorId),
    Pause(MonitorId),
    Resume(MonitorId),
    Remove(MonitorId),
}

/// A [`MonitorControl`] that records its calls, and answers
/// [`SchedulerStopped`] to each once `stopped` is set.
#[derive(Debug, Default)]
struct Recorder {
    calls: Mutex<Vec<Call>>,
    stopped: AtomicBool,
    /// A store closed by the next `remove`, so what the handler stores
    /// after it fails.
    close_on_remove: Mutex<Option<Store>>,
}

impl Recorder {
    fn record(&self, call: Call) -> ControlFuture<'_> {
        self.calls.lock().unwrap().push(call);
        let stopped = self.stopped.load(Ordering::SeqCst);
        Box::pin(async move { if stopped { Err(SchedulerStopped) } else { Ok(()) } })
    }

    fn take(&self) -> Vec<Call> {
        std::mem::take(&mut self.calls.lock().unwrap())
    }

    fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
    }
}

impl MonitorControl for Recorder {
    fn add(&self, monitor: Monitor) -> ControlFuture<'_> {
        self.record(Call::Add(monitor.id))
    }

    fn restart(&self, id: MonitorId) -> ControlFuture<'_> {
        self.record(Call::Restart(id))
    }

    fn pause(&self, id: MonitorId) -> ControlFuture<'_> {
        self.record(Call::Pause(id))
    }

    fn resume(&self, id: MonitorId) -> ControlFuture<'_> {
        self.record(Call::Resume(id))
    }

    fn remove(&self, id: MonitorId) -> ControlFuture<'_> {
        let closing = self.close_on_remove.lock().unwrap().take();
        let removed = self.record(Call::Remove(id));
        Box::pin(async move {
            if let Some(store) = closing {
                store.close().await;
            }
            removed.await
        })
    }
}

struct App {
    router: Router,
    store: Store,
    control: Arc<Recorder>,
    cookie: String,
    dir: TempDir,
}

impl App {
    /// The app with an admin logged in, a recording control and a base URL.
    async fn new() -> Self {
        let (state, dir) = state().await;
        let store = state.store.clone();
        let control = Arc::new(Recorder::default());
        let state =
            state.with_monitor_control(control.clone()).with_base_url(BASE_URL.parse().unwrap());
        // The cheapest argon2id parameters keep the login fast in debug builds.
        let params = Params::new(Params::MIN_M_COST, 1, 1, None).unwrap();
        let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
        let password_hash = argon2.hash_password(PASSWORD.as_bytes()).unwrap().to_string();
        let admin = Admin { username: "admin".to_owned(), password_hash };
        assert!(store.create_admin(&admin).await.unwrap());
        let mut app = Self { router: router(state), store, control, cookie: String::new(), dir };
        let response = app.post("/login", &format!("username=admin&password={PASSWORD}")).await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        let set = response.headers().get(header::SET_COOKIE).unwrap().to_str().unwrap();
        app.cookie = set.split(';').next().unwrap().to_owned();
        app
    }

    async fn send(&self, request: Request<Body>) -> Response {
        self.router.clone().oneshot(request).await.unwrap()
    }

    async fn get(&self, uri: &str) -> Response {
        let request =
            Request::get(uri).header(header::COOKIE, &self.cookie).body(Body::empty()).unwrap();
        self.send(request).await
    }

    /// A form post from one of valycheck's own pages.
    async fn post(&self, uri: &str, form: &str) -> Response {
        let request = Request::post(uri)
            .header(header::COOKIE, &self.cookie)
            .header(header::HOST, HOST)
            .header(header::ORIGIN, ORIGIN)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(form.to_owned()))
            .unwrap();
        self.send(request).await
    }

    async fn post_fields(&self, uri: &str, fields: &[(&str, &str)]) -> Response {
        self.post(uri, &encode(fields)).await
    }

    /// Runs `sql` on the database as it is, past the store's own checks,
    /// as a hand edit or an older version would write a row.
    async fn execute(&self, sql: &'static str) {
        let options = sqlx::sqlite::SqliteConnectOptions::new()
            .filename(self.dir.path().join("valycheck.db"));
        let pool = sqlx::SqlitePool::connect_with(options).await.unwrap();
        sqlx::query(sql).execute(&pool).await.unwrap();
        pool.close().await;
    }

    async fn only_monitor(&self) -> Monitor {
        let mut monitors = self.store.monitors().await.unwrap();
        assert_eq!(monitors.len(), 1, "{monitors:?}");
        monitors.remove(0)
    }

    /// A file monitor named `name`, as the scheduler's config sync stores it.
    async fn file_monitor(&self, name: &str) -> Monitor {
        let check = r#"[[monitor]]
name = "NAME"
interval = "30s"
check = { tcp = { host = "db", port = 5432 } }
"#
        .replace("NAME", name);
        #[derive(serde::Deserialize)]
        struct File {
            monitor: Vec<Monitor>,
        }
        let monitor = toml::from_str::<File>(&check).unwrap().monitor.remove(0);
        self.store.upsert_file_monitor(&monitor).await.unwrap();
        monitor
    }
}

/// `fields` as an `application/x-www-form-urlencoded` body.
fn encode(fields: &[(&str, &str)]) -> String {
    let escape = |text: &str| {
        text.bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                    char::from(b).to_string()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect::<String>()
    };
    fields.iter().map(|(k, v)| format!("{}={}", escape(k), escape(v))).collect::<Vec<_>>().join("&")
}

fn location(response: &Response) -> &str {
    response.headers().get(header::LOCATION).unwrap().to_str().unwrap()
}

async fn body(response: Response) -> String {
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

fn http_fields<'a>(name: &'a str, extra: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
    let mut fields = vec![
        ("kind", "http"),
        ("name", name),
        ("interval", "30s"),
        ("retries", "2"),
        ("labels", "env=prod\nteam = core"),
        ("url", "https://example.com/health"),
        ("method", "GET"),
        ("headers", "Accept: application/json"),
        ("timeout", "5s"),
        ("tls", "verify"),
        ("assert_kind", "status"),
        ("assert_pointer", ""),
        ("assert_op", "eq"),
        ("assert_value", "2xx"),
        ("assert_kind", "json_pointer"),
        ("assert_pointer", "/status"),
        ("assert_op", "eq"),
        ("assert_value", "ok"),
        ("assert_kind", ""),
        ("assert_pointer", ""),
        ("assert_op", "eq"),
        ("assert_value", ""),
    ];
    fields.extend_from_slice(extra);
    fields
}

fn expected_http(id: MonitorId, name: &str) -> Monitor {
    #[derive(serde::Deserialize)]
    struct Def {
        check: Check,
    }
    let def: Def = toml::from_str(
        r#"check = { http = { url = "https://example.com/health", headers = { Accept = "application/json" }, timeout = "5s", assert = [{ status = "2xx" }, { json_pointer = { pointer = "/status", value = "ok" } }] } }"#,
    )
    .unwrap();
    Monitor::new(valycheck_core::MonitorParts {
        id,
        name: name.to_owned(),
        interval: "30s".parse().unwrap(),
        retries: 2,
        labels: [("env", "prod"), ("team", "core")]
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .into(),
        source: Source::Ui,
        badges: false,
        check: def.check,
    })
    .unwrap()
}

#[tokio::test]
async fn the_new_page_has_a_form_per_kind() {
    let app = App::new().await;
    for (kind, field) in [
        ("http", "name=\"url\""),
        ("tcp", "name=\"port\""),
        ("dns", "name=\"dns_name\""),
        ("ping", "name=\"count\""),
        ("push", "name=\"grace\""),
        ("postgres", "name=\"query\""),
        ("mysql", "name=\"query\""),
        ("redis", "name=\"url\""),
        ("docker", "name=\"container\""),
        ("smtp", "name=\"smtp_tls\""),
        ("snmp", "name=\"oid\""),
        ("mqtt", "name=\"topic\""),
        ("websocket", "name=\"expect\""),
    ] {
        let response = app.get(&format!("/monitors/new?kind={kind}")).await;
        assert_eq!(response.status(), StatusCode::OK, "{kind}");
        let html = body(response).await;
        assert!(html.contains(field), "{kind}: {html}");
        assert!(html.contains(&format!("name=\"kind\" value=\"{kind}\"")), "{kind}");
    }
    let html = body(app.get("/monitors/new").await).await;
    assert!(html.contains("name=\"assert_kind\""), "{html}");

    let row = body(app.get("/monitors/new/assertion").await).await;
    assert!(row.starts_with("<div class=\"assertion\">"), "{row}");
}

#[tokio::test]
async fn creating_an_http_monitor_stores_and_starts_it() {
    let app = App::new().await;
    let response = app.post_fields("/monitors/new", &http_fields("api", &[])).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    let monitor = app.only_monitor().await;
    assert_eq!(location(&response), format!("/monitors/{}/edit", monitor.id));
    assert!(monitor.id.as_str().starts_with("ui-"), "{}", monitor.id);
    assert_eq!(monitor.id.as_str().len(), "ui-".len() + 16);
    assert_eq!(monitor, expected_http(monitor.id.clone(), "api"));
    assert_eq!(app.control.take(), [Call::Add(monitor.id.clone())]);

    let html = body(app.get(&format!("/monitors/{}/edit", monitor.id)).await).await;
    assert!(html.contains("value=\"https://example.com/health\""), "{html}");
    assert!(html.contains("<option value=\"json_pointer\" selected>"), "{html}");
}

#[tokio::test]
async fn a_push_monitor_gets_a_random_token_and_shows_its_url() {
    let app = App::new().await;
    let fields = [("kind", "push"), ("name", "cron"), ("interval", "1h"), ("grace", "5m")];
    assert_eq!(app.post_fields("/monitors/new", &fields).await.status(), StatusCode::SEE_OTHER);
    let monitor = app.only_monitor().await;
    let Check::Push(push) = &monitor.check else { panic!("not push: {monitor:?}") };
    assert_eq!(push.token().len(), 64, "256 bits as hex");
    assert!(push.token().bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(push.grace, Some("5m".parse().unwrap()));

    let response = app.get(&format!("/monitors/{}/edit", monitor.id)).await;
    // The token is on the page, so the browser keeps no copy of it.
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let html = body(response).await;
    assert!(html.contains(&format!("https://status.example.com/push/{}", push.token())), "{html}");

    // Shown again after a mistake, it is not stored either.
    let path = format!("/monitors/{}/edit", monitor.id);
    let wrong = [("kind", "push"), ("name", "cron"), ("interval", "often"), ("grace", "")];
    let response = app.post_fields(&path, &wrong).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");

    // Editing keeps the token; a second monitor gets another.
    let edit = [("kind", "push"), ("name", "cron"), ("interval", "2h"), ("grace", "")];
    assert_eq!(app.post_fields(&path, &edit).await.status(), StatusCode::SEE_OTHER);
    let edited = app.only_monitor().await;
    assert_eq!(
        edited.check,
        Check::Push(valycheck_core::PushCheck::new(push.token().to_owned()).unwrap())
    );
    let other = [("kind", "push"), ("name", "cron2"), ("interval", "1h")];
    app.post_fields("/monitors/new", &other).await;
    let tokens: Vec<_> = app
        .store
        .monitors()
        .await
        .unwrap()
        .into_iter()
        .filter_map(|m| match m.check {
            Check::Push(p) => Some(p.token().to_owned()),
            _ => None,
        })
        .collect();
    assert_eq!(tokens.len(), 2);
    assert_ne!(tokens[0], tokens[1]);
}

#[tokio::test]
async fn invalid_forms_are_shown_again_with_the_error_and_store_nothing() {
    let app = App::new().await;
    app.post_fields("/monitors/new", &http_fields("taken", &[])).await;
    app.control.take();
    let cases: [(&[(&str, &str)], &str); 8] = [
        (&[("name", " ")], "Name is required."),
        (&[("interval", "soon")], "Interval: invalid duration `soon`"),
        (&[("interval", "500ms")], "Interval 500ms is below the minimum of 1s."),
        (&[("labels", "kind=web")], "Label `kind` is reserved"),
        (
            &[("assert_kind", "status"), ("assert_value", "2xy")],
            "Assertion 3: invalid status range `2xy`",
        ),
        (&[("method", "FETCH")], "Method: `FETCH` is not one of the choices."),
        (&[("url", "")], "URL is required."),
        (&[("name", "taken")], "Name: another monitor is called `taken`."),
    ];
    for (changes, message) in cases {
        let mut fields = http_fields("api", &[]);
        for (key, value) in changes {
            match fields.iter_mut().rev().find(|(k, _)| k == key) {
                // A repeated assertion field changes the last, blank row.
                Some(field) => field.1 = value,
                None => fields.push((key, value)),
            }
        }
        let response = app.post_fields("/monitors/new", &fields).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY, "{message}");
        // What was typed, credentials included, is not kept by the browser.
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store", "{message}");
        let html = body(response).await;
        let escaped = message.replace('<', "&lt;");
        assert!(html.contains(&escaped), "{message}: {html}");
        // The form comes back as typed.
        assert!(
            html.contains("value=\"https://example.com/health\"") || message.starts_with("URL")
        );
    }
    let tcp = [("kind", "tcp"), ("name", "db"), ("interval", "30s"), ("host", "db"), ("port", "x")];
    let response = app.post_fields("/monitors/new", &tcp).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body(response).await.contains("Port: `x` is not a number from 0 to 65535."));
    let unknown = [("kind", "smtp"), ("name", "mail")];
    let response = app.post_fields("/monitors/new", &unknown).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");

    assert_eq!(app.store.monitors().await.unwrap().len(), 1);
    assert_eq!(app.control.take(), []);
}

#[tokio::test]
async fn editing_a_ui_monitor_updates_and_restarts_it() {
    let app = App::new().await;
    app.post_fields("/monitors/new", &http_fields("api", &[])).await;
    let id = app.only_monitor().await.id;
    app.control.take();

    let path = format!("/monitors/{id}/edit");
    let response = app.post_fields(&path, &http_fields("api v2", &[])).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(location(&response), path);
    assert_eq!(app.only_monitor().await, expected_http(id.clone(), "api v2"));
    assert_eq!(app.control.take(), [Call::Restart(id.clone())]);

    let response = app.post_fields(&path, &http_fields("api v3", &[("interval", "0s")])).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body(response).await.contains("value=\"api v3\""));
    assert_eq!(app.only_monitor().await.name(), "api v2");
    assert_eq!(app.control.take(), []);
}

#[tokio::test]
async fn pausing_and_resuming_a_ui_monitor_sets_its_health_and_restarts_it() {
    let app = App::new().await;
    app.post_fields("/monitors/new", &http_fields("api", &[])).await;
    let id = app.only_monitor().await.id;
    app.control.take();

    let response = app.post(&format!("/monitors/{id}/pause"), "").await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(app.store.state(&id).await.unwrap(), Some(Health::Paused));
    assert_eq!(app.control.take(), [Call::Pause(id.clone())]);
    let html = body(app.get(&format!("/monitors/{id}/edit")).await).await;
    assert!(html.contains("/resume"), "{html}");

    let response = app.post(&format!("/monitors/{id}/resume"), "").await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(app.store.state(&id).await.unwrap(), Some(Health::Up));
    assert_eq!(app.control.take(), [Call::Resume(id.clone())]);

    // Resuming a monitor that is not paused changes nothing.
    app.store.set_state(&id, Health::Down).await.unwrap();
    app.post(&format!("/monitors/{id}/resume"), "").await;
    assert_eq!(app.store.state(&id).await.unwrap(), Some(Health::Down));
    assert_eq!(app.control.take(), []);
}

#[tokio::test]
async fn deleting_a_ui_monitor_stops_and_deletes_it() {
    let app = App::new().await;
    app.post_fields("/monitors/new", &http_fields("api", &[])).await;
    let id = app.only_monitor().await.id;
    app.control.take();

    let request = Request::post(format!("/monitors/{id}/delete"))
        .header(header::COOKIE, &app.cookie)
        .header("hx-request", "true")
        .body(Body::empty())
        .unwrap();
    let response = app.send(request).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers().get("hx-redirect").unwrap(), "/");
    assert_eq!(app.store.monitors().await.unwrap(), []);
    assert_eq!(app.control.take(), [Call::Remove(id.clone())]);

    assert_eq!(
        app.post(&format!("/monitors/{id}/delete"), "").await.status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn a_file_monitor_is_read_only_and_refused_server_side() {
    let app = App::new().await;
    let monitor = app.file_monitor("db main").await;
    let path = "/monitors/db%20main";

    let html = body(app.get(&format!("{path}/edit")).await).await;
    assert!(html.contains("Managed by valycheck.toml"), "{html}");
    assert!(html.contains("<fieldset disabled>"), "{html}");
    assert!(!html.contains("/delete"), "{html}");

    let tcp =
        [("kind", "tcp"), ("name", "db main"), ("interval", "1s"), ("host", "x"), ("port", "1")];
    for (uri, form) in [
        (format!("{path}/edit"), encode(&tcp)),
        (format!("{path}/pause"), String::new()),
        (format!("{path}/resume"), String::new()),
        (format!("{path}/delete"), String::new()),
    ] {
        let response = app.post(&uri, &form).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{uri}");
        assert!(body(response).await.contains("valycheck.toml"), "{uri}");
    }
    assert_eq!(app.only_monitor().await, monitor);
    assert_eq!(app.store.state(&monitor.id).await.unwrap(), None);
    assert_eq!(app.control.take(), []);
}

#[tokio::test]
async fn a_file_monitor_that_left_the_config_can_be_deleted() {
    let app = App::new().await;
    let monitor = app.file_monitor("old").await;
    // What the scheduler's config sync does when the monitor leaves the file.
    app.store.set_state(&monitor.id, Health::Paused).await.unwrap();

    let html = body(app.get("/monitors/old/edit").await).await;
    assert!(html.contains("no longer in valycheck.toml"), "{html}");
    assert!(html.contains("/monitors/old/delete"), "{html}");
    assert!(!html.contains("/resume"), "{html}");

    let response = app.post("/monitors/old/resume", "").await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let response = app.post("/monitors/old/delete", "").await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(location(&response), "/");
    assert_eq!(app.store.monitors().await.unwrap(), []);
    assert_eq!(app.control.take(), [Call::Remove(monitor.id)]);
}

#[tokio::test]
async fn a_monitor_that_no_longer_loads_can_be_deleted_from_the_list() {
    let app = App::new().await;
    app.post_fields("/monitors/new", &http_fields("api", &[])).await;
    let id = app.only_monitor().await.id;
    app.control.take();
    // Below the 1s minimum, as an older version or a hand edit could store.
    app.execute("UPDATE monitors SET interval = '500ms'").await;
    assert_eq!(app.store.monitors().await.unwrap(), []);
    assert_eq!(app.store.unloadable_monitors().await.unwrap().len(), 1);

    let html = body(app.get("/").await).await;
    let delete = format!("/monitors/{id}/delete");
    assert!(html.contains(&format!(r#"action="{delete}""#)), "{html}");

    let response = app.post(&delete, "").await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(location(&response), "/");
    assert!(app.store.unloadable_monitors().await.unwrap().is_empty());
    assert_eq!(app.control.take(), [Call::Remove(id)]);
}

#[tokio::test]
async fn unknown_monitors_are_not_found() {
    let app = App::new().await;
    assert_eq!(app.get("/monitors/nope/edit").await.status(), StatusCode::NOT_FOUND);
    for action in ["edit", "pause", "resume", "delete"] {
        let response =
            app.post_fields(&format!("/monitors/nope/{action}"), &http_fields("a", &[])).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{action}");
    }
}

#[tokio::test]
async fn changes_need_a_same_origin_request_and_a_login() {
    let app = App::new().await;
    let cross_site = Request::post("/monitors/new")
        .header(header::COOKIE, &app.cookie)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(encode(&http_fields("api", &[]))))
        .unwrap();
    assert_eq!(app.send(cross_site).await.status(), StatusCode::FORBIDDEN);
    let anonymous = Request::get("/monitors/new").body(Body::empty()).unwrap();
    assert_eq!(app.send(anonymous).await.status(), StatusCode::SEE_OTHER);
    assert_eq!(app.store.monitors().await.unwrap(), []);
}

/// The page a stored change gets when the scheduler has stopped.
const STOPPED: &str = "The change is saved, but the scheduler is not running";

#[tokio::test]
async fn changes_are_stored_when_the_scheduler_has_stopped() {
    let app = App::new().await;
    app.control.stop();

    let response = app.post_fields("/monitors/new", &http_fields("api", &[])).await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(body(response).await.contains(STOPPED));
    let id = app.only_monitor().await.id;
    assert_eq!(app.only_monitor().await, expected_http(id.clone(), "api"));
    assert_eq!(app.control.take(), [Call::Add(id.clone())]);

    let path = format!("/monitors/{id}/edit");
    let response = app.post_fields(&path, &http_fields("api v2", &[])).await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(body(response).await.contains(STOPPED));
    assert_eq!(app.only_monitor().await, expected_http(id.clone(), "api v2"));
    assert_eq!(app.control.take(), [Call::Restart(id.clone())]);

    let response = app.post(&format!("/monitors/{id}/pause"), "").await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(body(response).await.contains(STOPPED));
    assert_eq!(app.store.state(&id).await.unwrap(), Some(Health::Paused));
    assert_eq!(app.control.take(), [Call::Pause(id.clone())]);

    let response = app.post(&format!("/monitors/{id}/resume"), "").await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(body(response).await.contains(STOPPED));
    assert_eq!(app.store.state(&id).await.unwrap(), Some(Health::Up));
    assert_eq!(app.control.take(), [Call::Resume(id.clone())]);
}

#[tokio::test]
async fn deleting_while_the_scheduler_has_stopped_deletes_the_monitor() {
    let app = App::new().await;
    app.post_fields("/monitors/new", &http_fields("api", &[])).await;
    let id = app.only_monitor().await.id;
    app.control.take();
    app.control.stop();

    let response = app.post(&format!("/monitors/{id}/delete"), "").await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(location(&response), "/");
    assert_eq!(app.store.monitors().await.unwrap(), []);
    assert_eq!(app.control.take(), [Call::Remove(id)]);
}

#[tokio::test]
async fn a_delete_the_store_refuses_starts_the_stopped_monitor_again() {
    let app = App::new().await;
    app.post_fields("/monitors/new", &http_fields("api", &[])).await;
    let id = app.only_monitor().await.id;
    app.control.take();
    *app.control.close_on_remove.lock().unwrap() = Some(app.store.clone());

    let (_guard, logs) = capture_logs();
    let response = app.post(&format!("/monitors/{id}/delete"), "").await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    // Still stored, so started again rather than left stopped.
    assert_eq!(app.control.take(), [Call::Remove(id.clone()), Call::Restart(id)]);
    assert!(logs.text().contains("monitor management failed"), "{}", logs.text());
}

#[tokio::test]
async fn a_name_the_store_refuses_is_a_form_error() {
    let (state, _dir) = state().await;
    let first = expected_http(MonitorId::new("ui-1"), "api");
    state.store.insert_monitor(&first).await.unwrap();
    // A second monitor that passed `check_name_free` before the first was
    // stored, as when two creates race.
    let second = expected_http(MonitorId::new("ui-2"), "api");
    let cause = state.store.insert_monitor(&second).await.unwrap_err();
    let error = super::store_failed(cause).unwrap();
    assert_eq!(error.0, "Name: another monitor is called `api`.");

    let renamed = expected_http(MonitorId::new("ui-1"), "web");
    state.store.insert_monitor(&expected_http(MonitorId::new("ui-3"), "web")).await.unwrap();
    let cause = state.store.update_monitor(&renamed).await.unwrap_err();
    let error = super::store_failed(cause).unwrap();
    assert_eq!(error.0, "Name: another monitor is called `web`.");

    // Any other failure is a logged 500.
    let (_guard, logs) = capture_logs();
    let cause = valycheck_store::Error::Unsupported("the test failure");
    let failure = super::store_failed(cause).unwrap_err();
    let response = failure.into_response();
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert!(logs.text().contains("the test failure"), "{}", logs.text());
}
