//! The binary as a whole: the example config, the web server's wiring, the
//! admin subcommand, the status pages and signals.

use std::{fs, path::PathBuf};

use toml::Value;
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

/// The table at `key` in `table`.
fn table<'a>(parent: &'a mut toml::Table, key: &str) -> &'a mut toml::Table {
    parent.get_mut(key).expect(key).as_table_mut().expect("a table")
}

/// `url` addressed to `authority` instead: the scheme and the path with its
/// query kept, the host, the port and any user info dropped.
fn readdressed(url: &str, authority: &str) -> String {
    let (scheme, rest) = url.split_once("://").expect("an absolute url");
    let path = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len())).1;
    format!("{scheme}://{authority}{path}")
}

/// The check `kind`'s options connected to the loopback port `refused`, which
/// nothing listens on, or, for Docker, to the socket `docker_host`.
fn sandboxed_check(kind: &str, check: &mut toml::Table, refused: u16, docker_host: &str) {
    let local = format!("127.0.0.1:{refused}");
    match kind {
        "http" | "websocket" | "postgres" | "mysql" | "redis" | "mqtt" => {
            let url = check.get("url").and_then(Value::as_str).expect("a url");
            check.insert("url".into(), readdressed(url, &local).into());
        }
        "tcp" | "smtp" | "snmp" => {
            check.insert("host".into(), "127.0.0.1".into());
            check.insert("port".into(), i32::from(refused).into());
        }
        "dns" => {
            check.insert("resolver".into(), local.as_str().into());
        }
        "ping" => {
            check.insert("host".into(), "127.0.0.1".into());
        }
        "docker" => {
            check.insert("host".into(), docker_host.into());
        }
        // Nothing to connect to: a push monitor is called.
        "push" => {}
        other => panic!("the example has a {other} check the sandbox does not know"),
    }
}

/// Every `url` directly under a table of `parent` addressed to `local`.
fn local_urls(parent: &mut toml::Table, local: &str) {
    let urls: Vec<(String, String)> = parent
        .iter()
        .filter_map(|(kind, table)| {
            let url = table.get("url").and_then(Value::as_str)?;
            Some((kind.clone(), readdressed(url, local)))
        })
        .collect();
    for (kind, url) in urls {
        table(parent, &kind).insert("url".into(), url.into());
    }
}

/// The example config for the sandbox: as shipped, with every host a
/// loopback one, so nothing leaves the machine whatever the network and
/// whatever else runs on the host. The checks, the SMTP server and the
/// receivers' webhooks connect to `refused`, a port nothing listens on; the
/// Docker check asks the temporary socket `docker_host`.
fn sandboxed_example(refused: u16, docker_host: &str) -> String {
    let local = format!("127.0.0.1:{refused}");
    let text = fs::read_to_string(example()).unwrap();
    let mut config: toml::Table = toml::from_str(&text).unwrap();
    let monitors = config.get_mut("monitor").expect("monitors").as_array_mut().unwrap();
    for monitor in monitors {
        let check = table(monitor.as_table_mut().expect("a monitor"), "check");
        for (kind, check) in check {
            let check = check.as_table_mut().expect("a check's options");
            sandboxed_check(kind, check, refused, docker_host);
        }
    }
    let smtp = table(&mut config, "smtp");
    smtp.insert("host".into(), "127.0.0.1".into());
    smtp.insert("port".into(), i32::from(refused).into());
    let receivers = config.get_mut("receiver").expect("receivers").as_array_mut().unwrap();
    for receiver in receivers {
        // A webhook or an Alertmanager: an email receiver has no URL.
        local_urls(receiver.as_table_mut().expect("a receiver"), &local);
    }
    toml::to_string(&config).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_example_config_runs_and_serves_metrics_monitors() {
    let (_docker, docker_host) = fixtures::docker_server();
    let sandbox = Sandbox::new(&sandboxed_example(fixtures::closed_port().await, &docker_host));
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
