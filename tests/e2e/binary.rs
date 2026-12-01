//! The binary as a whole: the example config, the web server's wiring, the
//! admin subcommand, the status pages and signals.

use std::path::PathBuf;

use valycheck_core::{Health, MonitorId};

use crate::{
    fixtures,
    harness::{PASSWORD, Sandbox, Valycheck, beats, eventually, get, login, monitor, set_password},
};

/// The example `valycheck.toml` committed at `examples/`.
fn example() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/valycheck.toml")
}

#[test]
fn the_example_config_passes_check_config() {
    let sandbox = Sandbox::new("");
    let output =
        sandbox.command().arg("--check-config").arg("--config").arg(example()).output().unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let monitors = "monitors = website, api, database, dns, gateway, nightly-backup, postgres, mysql, cache, app-container, mail, uplink, broker, live-feed\n";
    assert!(stdout.contains(monitors), "{stdout}");
    assert!(stdout.contains("receivers = chat, oncall-mail\n"), "{stdout}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_example_config_runs_and_serves_metrics_monitors() {
    let sandbox = Sandbox::new(&std::fs::read_to_string(example()).unwrap());
    let mut app = Valycheck::start(sandbox, &[]).await;
    assert_eq!(get(app.addr, "/healthz", &[]).await.body, "ok");
    let response = get(app.addr, "/metrics/monitors", &[]).await;
    assert_eq!(response.status, 200, "{response:?}");
    let names = [
        "website",
        "api",
        "database",
        "dns",
        "gateway",
        "nightly-backup",
        "app-container",
        "live-feed",
    ];
    for name in names {
        let series = format!("valycheck_monitor_health{{monitor=\"{name}\",");
        assert!(response.body.contains(&series), "no {series} in:\n{}", response.body);
    }
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_metrics_token_guards_metrics_the_scheduler_feeds() {
    let server = fixtures::http_server().await;
    let check = format!("{{ http = {{ url = \"http://{server}/up\" }} }}");
    let sandbox = Sandbox::new(&monitor("web", 0, &check));
    let mut app = Valycheck::start(sandbox, &[("VALYCHECK_METRICS_TOKEN", "t0ken")]).await;
    let store = app.store().await;
    eventually("a beat", async || beats(&store, "web").await.pop()).await;

    for path in ["/metrics", "/metrics/monitors"] {
        assert_eq!(get(app.addr, path, &[]).await.status, 401, "{path}");
        assert_eq!(get(app.addr, path, &[("Authorization", "Bearer nope")]).await.status, 401);
    }
    let bearer = [("Authorization", "Bearer t0ken")];
    let own = get(app.addr, "/metrics", &bearer).await;
    assert_eq!(own.status, 200);
    // The scheduler records into the metrics the web server serves.
    for line in [
        "valycheck_check_duration_seconds_count{kind=\"http\"}",
        "valycheck_store_query_duration_seconds_count{query=\"append_beat\"}",
    ] {
        assert!(own.body.contains(line), "no {line} in:\n{}", own.body);
    }
    let monitors = get(app.addr, "/metrics/monitors", &bearer).await;
    assert!(monitors.body.contains("valycheck_monitor_up{monitor=\"web\",kind=\"http\"} 1"));
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_configured_status_page_is_public() {
    let open = fixtures::open_port().await;
    let port = open.local_addr().unwrap().port();
    let check = format!("{{ tcp = {{ host = \"127.0.0.1\", port = {port} }} }}");
    let table = |name: &str, env: &str| {
        format!(
            "[[monitor]]\nname = \"{name}\"\ninterval = \"1s\"\nlabels = {{ env = \"{env}\" }}\ncheck = {check}\n\n"
        )
    };
    let page = "[[status_page]]\nslug = \"public\"\ntitle = \"Example status\"\nmatchers = [\"env = prod\"]\n";
    let config = format!("{}{}{page}", table("shop", "prod"), table("internal-db", "dev"));
    let mut app = Valycheck::start(Sandbox::new(&config), &[]).await;
    let store = app.store().await;
    eventually("a beat of shop", async || beats(&store, "shop").await.pop()).await;

    // No admin, no session: the page is served all the same.
    let response = get(app.addr, "/status/public", &[]).await;
    assert_eq!(response.status, 200, "{response:?}");
    assert!(response.body.contains("Example status"), "{}", response.body);
    assert!(response.body.contains("shop"), "{}", response.body);
    assert!(!response.body.contains("internal-db"), "{}", response.body);
    assert_eq!(get(app.addr, "/status/missing", &[]).await.status, 404);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn admin_set_password_sets_the_login_and_ends_sessions() {
    let sandbox = Sandbox::new("");
    let (ok, out) = set_password(&sandbox, &[], PASSWORD);
    assert!(!ok && out.contains("--username"), "{out}");
    let (ok, out) = set_password(&sandbox, &["--username", "admin"], "short");
    assert!(!ok && out.contains("12 characters"), "{out}");
    let (ok, out) = set_password(&sandbox, &["--username", "admin"], PASSWORD);
    assert!(ok, "{out}");

    let mut app = Valycheck::start(sandbox, &[("VALYCHECK_SECURE_COOKIE", "false")]).await;
    assert_eq!(login(&app, "wrong password!").await.0, 401);
    let (status, cookie) = login(&app, PASSWORD).await;
    assert_eq!(status, 303);
    let cookie = cookie.expect("a session cookie");
    assert!(!cookie.contains("Secure"), "{cookie}");
    let session = cookie.split(';').next().unwrap().to_owned();
    assert_eq!(get(app.addr, "/", &[("Cookie", &session)]).await.status, 200);

    // Setting it again, with the server running, logs everyone out.
    let (ok, out) = set_password(app.sandbox(), &[], PASSWORD);
    assert!(ok, "{out}");
    assert_eq!(get(app.addr, "/", &[("Cookie", &session)]).await.status, 303);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn admin_disable_totp_turns_the_second_factor_off() {
    let sandbox = Sandbox::new("");
    let disable = |sandbox: &Sandbox| {
        let output = sandbox.command().args(["admin", "disable-totp"]).output().unwrap();
        let text = [output.stdout, output.stderr].concat();
        (output.status.success(), String::from_utf8(text).unwrap())
    };
    let (ok, out) = disable(&sandbox);
    assert!(!ok && out.contains("no database"), "{out}");

    let (ok, out) = set_password(&sandbox, &["--username", "admin"], PASSWORD);
    assert!(ok, "{out}");
    let store =
        valycheck_store::Store::open(&sandbox.data_dir().join("valycheck.db")).await.unwrap();
    assert!(store.enable_totp(b"12345678901234567890", 0, &["a".repeat(64)]).await.unwrap());
    store.close().await;

    let (ok, out) = disable(&sandbox);
    assert!(ok && out.contains("is off"), "{out}");
    let (ok, out) = disable(&sandbox);
    assert!(ok && out.contains("already off"), "{out}");
    let store =
        valycheck_store::Store::open(&sandbox.data_dir().join("valycheck.db")).await.unwrap();
    assert!(store.totp().await.unwrap().is_none());
    assert_eq!(store.recovery_codes_left().await.unwrap(), 0);
    store.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_session_cookie_is_secure_by_default() {
    let sandbox = Sandbox::new("");
    let (ok, out) = set_password(&sandbox, &["--username", "admin"], PASSWORD);
    assert!(ok, "{out}");
    let mut app = Valycheck::start(sandbox, &[]).await;
    let (status, cookie) = login(&app, PASSWORD).await;
    assert_eq!(status, 303);
    assert!(cookie.is_some_and(|c| c.contains("Secure")));
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn sighup_reloads_the_config() {
    let open = fixtures::open_port().await;
    let port = open.local_addr().unwrap().port();
    let check = format!("{{ tcp = {{ host = \"127.0.0.1\", port = {port} }} }}");
    let sandbox = Sandbox::new(&monitor("first", 0, &check));
    let mut app = Valycheck::start(sandbox, &[]).await;
    let store = app.store().await;
    eventually("a beat of first", async || beats(&store, "first").await.pop()).await;

    app.sandbox().write_config(&monitor("second", 0, &check));
    app.signal("HUP");
    eventually("a beat of second", async || beats(&store, "second").await.pop()).await;
    // Gone from the file: stopped and paused, its history kept.
    let first = MonitorId::new("first");
    eventually("first to pause", async || {
        (store.state(&first).await.unwrap() == Some(Health::Paused)).then_some(())
    })
    .await;
    assert_ne!(beats(&store, "first").await.len(), 0);
    app.stop().await;
}
