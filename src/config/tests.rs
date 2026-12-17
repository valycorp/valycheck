use std::fs;

use valycheck_notify::{Alert, MatchOp, Matcher, Receiver};

use super::*;

fn settings(args: &[&str]) -> Settings {
    Settings::try_parse_from(std::iter::once("valycheck").chain(args.iter().copied())).unwrap()
}

fn monitors(toml: &str) -> Vec<Monitor> {
    FileConfig::parse(toml).unwrap().monitors
}

const API: &str = r#"
[[monitor]]
name = "api"
interval = "30s"
check = { tcp = { host = "api", port = 443 } }
"#;

const DB: &str = r#"
[[monitor]]
name = "db"
interval = "30s"
check = { tcp = { host = "db", port = 5432 } }
"#;

/// The full example file from `plans/PLAN.md`, verbatim.
const PLAN_EXAMPLE: &str = r#"
[[monitor]]
name = "api"
interval = "30s"
retries = 2
labels = { team = "core", env = "prod" }
check = { http = { url = "https://api.example.com/health", assert = [{ status = "2xx" }, { body_contains = "ok" }] } }

[smtp]
host = "smtp.example.com"
from = "valycheck@example.com"

[[receiver]]
name = "oncall-mail"
email = { to = ["ops@example.com"] }

[[route]]
match = { env = "prod" }
receiver = "oncall-mail"
repeat = "4h"
"#;

#[test]
fn defaults_apply_without_flags() {
    // Only meaningful without VALYCHECK_* in the test environment.
    if std::env::vars().any(|(k, _)| k.starts_with("VALYCHECK_")) {
        return;
    }
    let s = settings(&[]);
    assert_eq!(s.listen, "127.0.0.1:3001".parse().unwrap());
    assert_eq!(s.data_dir, PathBuf::from("data"));
    assert_eq!(s.log.to_string(), "info");
    assert_eq!(s.base_url, None);
    assert_eq!(s.trusted_proxies, Vec::<IpAddr>::new());
    assert_eq!(s.config, None);
    assert_eq!(s.retention.as_duration(), Duration::from_hours(30 * 24));
    assert!(s.secure_cookie);
    assert_eq!(s.metrics_token, None);
    assert_eq!(s.command, None);
}

#[test]
fn flags_parse_into_types() {
    let s = settings(&[
        "--listen=0.0.0.0:8080",
        "--data-dir=/var/lib/valycheck",
        "--log=debug",
        "--base-url=https://up.example.com",
        "--config=/etc/valycheck.toml",
        "--retention=720h",
        "--trusted-proxy=10.0.0.1,::1",
    ]);
    assert_eq!(s.listen, "0.0.0.0:8080".parse().unwrap());
    assert_eq!(s.data_dir, PathBuf::from("/var/lib/valycheck"));
    assert_eq!(s.base_url.as_ref().map(BaseUrl::as_str), Some("https://up.example.com"));
    assert_eq!(s.config, Some(PathBuf::from("/etc/valycheck.toml")));
    assert_eq!(s.retention.as_duration(), Duration::from_hours(720));
    let proxies: Vec<IpAddr> = vec!["10.0.0.1".parse().unwrap(), "::1".parse().unwrap()];
    assert_eq!(s.trusted_proxies, proxies);
}

#[test]
fn bad_flag_values_are_rejected() {
    let parse = |arg: &str| Settings::try_parse_from(["valycheck", arg]).unwrap_err().to_string();
    assert!(parse("--listen=localhost").contains("--listen"));
    assert!(parse("--base-url=up.example.com").contains("VALYCHECK_BASE_URL"));
    assert!(parse("--trusted-proxy=proxy.local").contains("--trusted-proxy"));
    for bad in ["--retention=0d", "--retention=soon", "--retention=-1d"] {
        let err = parse(bad);
        assert!(err.contains("\"30d\""), "{bad}: {err}");
    }
}

#[test]
fn secure_cookie_takes_a_boolean_value() {
    for (arg, want) in [("--secure-cookie=false", false), ("--secure-cookie=no", false)] {
        assert_eq!(settings(&[arg]).secure_cookie, want, "{arg}");
    }
    assert!(settings(&["--secure-cookie=true"]).secure_cookie);
    assert!(Settings::try_parse_from(["valycheck", "--secure-cookie=maybe"]).is_err());
}

#[test]
fn the_metrics_token_is_kept_out_of_debug_and_summary() {
    let s = settings(&["--metrics-token=s3cret"]);
    assert_eq!(s.metrics_token.as_ref().map(Secret::expose), Some("s3cret"));
    assert!(!format!("{s:?}").contains("s3cret"));
    let summary = s.summary(&FileConfig::default());
    assert!(summary.contains("metrics_token = (set)\n"), "{summary}");
    assert!(!summary.contains("s3cret"), "{summary}");
    for bad in ["--metrics-token=", "--metrics-token=a b"] {
        assert!(Settings::try_parse_from(["valycheck", bad]).is_err(), "{bad}");
    }
}

#[test]
fn google_login_needs_its_secret_emails_and_the_base_url() {
    let full = [
        "--google-client-id=id.apps.googleusercontent.com",
        "--google-client-secret=s3cret",
        "--google-allowed-email=a@example.com,b@example.com",
        "--base-url=https://status.example.com",
    ];
    let s = settings(&full);
    assert_eq!(s.google_allowed_emails, ["a@example.com", "b@example.com"]);
    let summary = s.summary(&FileConfig::default());
    assert!(summary.contains("google_client_id = id.apps.googleusercontent.com\n"), "{summary}");
    assert!(!summary.contains("s3cret") && !format!("{s:?}").contains("s3cret"), "{summary}");
    for left_out in 0..full.len() {
        let args = full.iter().enumerate().filter(|(i, _)| *i != left_out).map(|(_, arg)| *arg);
        let parsed = Settings::try_parse_from(std::iter::once("valycheck").chain(args));
        assert!(parsed.is_err(), "parsed without {}", full[left_out]);
    }
}

#[test]
fn a_rejected_metrics_token_is_not_repeated_in_the_error() {
    for (value, why) in [("s3cret tail", "must not contain whitespace"), ("", "must not be empty")]
    {
        let arg = format!("--metrics-token={value}");
        let err = Settings::try_parse_from(["valycheck", arg.as_str()]).unwrap_err().to_string();
        assert!(err.contains("--metrics-token"), "{err}");
        assert!(err.contains(why), "{err}");
        assert!(value.is_empty() || !err.contains(value), "{err}");
        assert!(!err.contains("s3cret"), "{err}");
    }
}

#[test]
fn the_database_is_sqlite_in_the_data_dir_unless_a_postgres_url_is_set() {
    let s = settings(&["--data-dir=/d"]);
    assert_eq!(s.database(), Database::Sqlite(PathBuf::from("/d/valycheck.db")));
    let summary = s.summary(&FileConfig::default());
    assert!(summary.contains("database = SQLite at /d/valycheck.db\n"), "{summary}");

    let s = settings(&["--database-url=postgres://valycheck:s3cret@db/valycheck"]);
    assert!(matches!(s.database(), Database::Postgres(_)));
    assert!(!format!("{s:?}").contains("s3cret"));
    let summary = s.summary(&FileConfig::default());
    let want = "database = Postgres at postgres://valycheck:***@db/valycheck\n";
    assert!(summary.contains(want), "{summary}");
    assert!(!summary.contains("s3cret"), "{summary}");
}

#[test]
fn a_bad_database_url_is_refused_without_repeating_it() {
    for bad in ["mysql://u:s3cret@db/x", "postgres://u:s3cret@db:port/x"] {
        let flag = format!("--database-url={bad}");
        let err = Settings::try_parse_from(["valycheck", flag.as_str()]).unwrap_err().to_string();
        assert!(err.contains("--database-url") && !err.contains("s3cret"), "{err}");
    }
}

#[test]
fn admin_set_password_is_a_subcommand() {
    let s = settings(&["--data-dir=/d", "admin", "set-password", "--username=root"]);
    let want = AdminCommand::SetPassword { username: Some("root".to_owned()) };
    assert_eq!(s.command, Some(Command::Admin { action: want }));
    assert_eq!(s.data_dir, PathBuf::from("/d"));
    let s = settings(&["admin", "set-password"]);
    let want = AdminCommand::SetPassword { username: None };
    assert_eq!(s.command, Some(Command::Admin { action: want }));
    let s = settings(&["admin", "disable-totp"]);
    assert_eq!(s.command, Some(Command::Admin { action: AdminCommand::DisableTotp }));
}

#[test]
fn retention_accepts_days_and_keeps_its_text() {
    let r: Retention = "1w 2d".parse().unwrap();
    assert_eq!(r.as_duration(), Duration::from_hours(9 * 24));
    assert_eq!(r.to_string(), "1w 2d");
    assert!("1 month".parse::<Retention>().is_err());
}

#[test]
fn plan_example_parses_and_validates() {
    let config = FileConfig::parse(PLAN_EXAMPLE).unwrap();
    assert_eq!(config.monitors.len(), 1);
    assert_eq!(config.monitors[0].id, MonitorId::new("api"));
    assert_eq!(config.monitors[0].source, Source::File);

    let alerting = &config.alerting;
    let Some(Receiver::Email(mail)) = alerting.receiver("oncall-mail") else {
        panic!("{alerting:?}");
    };
    let to: Vec<String> = mail.to().iter().map(ToString::to_string).collect();
    assert_eq!(to, ["ops@example.com"]);
    let [route] = alerting.routes().routes() else { panic!("{alerting:?}") };
    assert_eq!(route.receiver(), "oncall-mail");
    assert_eq!(route.timing().repeat, Duration::from_hours(4));
    assert_eq!(route.matchers(), [Matcher::new("env", MatchOp::Equal, "prod").unwrap()]);

    let alert = Alert::firing(&config.monitors[0], jiff::Timestamp::UNIX_EPOCH);
    let routes: Vec<&str> =
        alerting.routes().matches(alert.labels()).iter().map(|r| r.receiver()).collect();
    assert_eq!(routes, ["oncall-mail"]);

    let smtp = config.smtp.as_ref().unwrap();
    assert_eq!((smtp.host.as_str(), smtp.port), ("smtp.example.com", 587));
    let summary = settings(&[]).summary(&config);
    assert!(summary.contains("smtp = smtp.example.com:587\n"), "{summary}");
}

#[test]
fn an_email_receiver_needs_the_smtp_table() {
    let without = PLAN_EXAMPLE
        .replace("[smtp]\nhost = \"smtp.example.com\"\nfrom = \"valycheck@example.com\"\n", "");
    assert_ne!(without, PLAN_EXAMPLE);
    assert_invalid(&without, &["receiver `oncall-mail` sends email", "[smtp]"]);
    // Webhooks alone need none.
    let hook = "[[receiver]]\nname = \"r\"\nwebhook = { url = \"https://h\" }\n";
    assert_eq!(FileConfig::parse(hook).unwrap().smtp, None);
    assert_invalid("[smtp]\nhost = \"h\"\nfrom = \"a@b.c\"\nport = \"x\"", &["port"]);
}

#[test]
fn empty_file_has_no_monitors() {
    assert_eq!(FileConfig::parse("").unwrap(), FileConfig::default());
}

fn assert_invalid(toml: &str, needles: &[&str]) {
    let err = FileConfig::parse(toml).unwrap_err();
    for needle in needles {
        assert!(err.contains(needle), "error lacks {needle:?}:\n{err}");
    }
}

#[test]
fn invalid_files_get_a_pointed_error() {
    assert_invalid(&format!("{API}{API}"), &["monitor name `api` is used more than once"]);
    assert_invalid(
        &API.replace("30s", "500ms"),
        &["monitor `api`: interval 500ms is below the minimum of 1s"],
    );
    assert_invalid(
        "[[monitors]]\nname = \"a\"",
        &["unknown field `monitors`", "`monitor`", "line 1"],
    );
    assert_invalid(&API.replace("port = 443", "port = \"https\""), &["port", "line 5"]);
    assert_invalid("receiver = 1", &["receiver"]);
    assert_invalid(
        &PLAN_EXAMPLE.replace("receiver = \"oncall-mail\"", "receiver = \"pager\""),
        &["route 1: receiver `pager` does not exist"],
    );
    let receiver = "[[receiver]]\nname = \"r\"\nwebhook = { url = \"https://h\" }\n";
    assert_invalid(&format!("{receiver}{receiver}"), &["receiver name `r` is used more than once"]);
    assert_invalid(
        &PLAN_EXAMPLE.replace("env = \"prod\" }", "env = \"prod\", kind = \"x\" }"),
        &["monitor `api`: label `kind` is reserved"],
    );
    assert_invalid(
        &PLAN_EXAMPLE.replace("env = \"prod\" }", "env = \"prod\", state = \"x\" }"),
        &["monitor `api`: label `state` is reserved"],
    );
    assert_invalid(
        &PLAN_EXAMPLE.replace("team = ", "\"team-name\" = \"a\", \"team.name\" = "),
        &["monitor `api`: labels `team-name` and `team.name` are both `team_name` in metrics"],
    );
    assert_invalid(
        &PLAN_EXAMPLE.replace("repeat = ", "repeat_every = "),
        &["unknown field `repeat_every`"],
    );
}

#[test]
fn load_names_the_file_in_its_errors() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let path = dir.join("bad.toml");
    fs::write(&path, format!("{API}{API}")).unwrap();
    let err = FileConfig::load(&path).unwrap_err().to_string();
    assert!(err.starts_with(&format!("invalid {}: ", path.display())), "{err}");
    let missing = dir.join("missing.toml");
    let err = FileConfig::load(&missing).unwrap_err().to_string();
    assert!(err.starts_with(&format!("cannot read {}: ", missing.display())), "{err}");
}

#[test]
fn diff_of_identical_configs_is_empty() {
    let all = monitors(&format!("{API}{DB}"));
    assert!(diff(&all, &all).is_empty());
    assert!(diff(&[], &[]).is_empty());
}

#[test]
fn diff_finds_added_changed_and_removed() {
    let old = monitors(&format!("{API}{DB}"));
    let web = API.replace("\"api\"", "\"web\"");
    let api_v2 = API.replace("30s", "1m");
    let new = monitors(&format!("{web}{api_v2}"));
    let d = diff(&old, &new);
    assert_eq!(d.added, vec![new[0].clone()]);
    assert_eq!(d.changed, vec![new[1].clone()]);
    assert_eq!(d.removed, vec![MonitorId::new("db")]);
}

#[test]
fn diff_detects_a_change_in_any_field() {
    let old = monitors(PLAN_EXAMPLE);
    for (from, to) in
        [("retries = 2", "retries = 3"), ("env = \"prod\"", "env = \"dev\""), ("2xx", "200")]
    {
        let new = monitors(&PLAN_EXAMPLE.replace(from, to));
        assert_eq!(diff(&old, &new).changed, new, "{from} -> {to}");
    }
}

#[test]
fn diff_ignores_ui_monitors() {
    let file = monitors(API);
    let mut ui = monitors(DB);
    ui[0].source = Source::Ui;
    assert_eq!(diff(&ui, &file).removed, Vec::<MonitorId>::new());
    assert_eq!(diff(&ui, &file).added, file);
    assert_eq!(diff(&file, &ui).added, Vec::<Monitor>::new());
    assert_eq!(diff(&file, &ui).removed, vec![MonitorId::new("api")]);
}

#[tokio::test]
async fn reload_swaps_a_valid_file_and_keeps_the_old_one_on_error() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("valycheck.toml");
    fs::write(&path, API).unwrap();
    let mut current = FileConfig::load(&path).unwrap();

    fs::write(&path, format!("{API}{DB}")).unwrap();
    let d = reload(&mut current, &path).await.unwrap();
    assert_eq!(d.added.len(), 1);
    assert_eq!(current.monitors.len(), 2);

    let before = current.clone();
    fs::write(&path, format!("{DB}{DB}")).unwrap();
    assert!(reload(&mut current, &path).await.is_err());
    assert_eq!(current, before);

    fs::remove_file(&path).unwrap();
    assert!(matches!(reload(&mut current, &path).await, Err(ConfigError::Read { .. })));
    assert_eq!(current, before);
}

const STATUS_PAGE: &str = r#"
[[status_page]]
slug = "public"
title = "Example status"
description = "Our public services."
matchers = ["env = prod"]
"#;

#[test]
fn status_pages_parse_and_select_by_labels() {
    let config = FileConfig::parse(&format!("{PLAN_EXAMPLE}{STATUS_PAGE}")).unwrap();
    let [page] = config.status_pages.as_slice() else { panic!("{config:?}") };
    assert_eq!(page.slug().as_str(), "public");
    assert_eq!(page.title(), "Example status");
    assert_eq!(page.description(), Some("Our public services."));
    assert!(page.selects(config.monitors[0].labels()));
    let summary = settings(&[]).summary(&config);
    assert!(summary.contains("status_pages = public\n"), "{summary}");
}

#[test]
fn invalid_status_pages_get_a_pointed_error() {
    assert_invalid(
        &format!("{STATUS_PAGE}{STATUS_PAGE}"),
        &["status page slug `public` is used more than once"],
    );
    assert_invalid(
        &STATUS_PAGE.replace("\"public\"", "\"Public Page\""),
        &["invalid slug `Public Page`"],
    );
    assert_invalid(
        &STATUS_PAGE.replace("env = prod", "monitor = api"),
        &["status page `public`: matcher", "not a monitor label"],
    );
    assert_invalid(
        &STATUS_PAGE.replace("title = \"Example status\"", "title = \"\""),
        &["status page `public`: the title is empty"],
    );
    assert_invalid(&STATUS_PAGE.replace("matchers", "match"), &["unknown field `match`"]);
    assert_invalid(&STATUS_PAGE.replace("env = prod", "env =~ prod"), &["regular expressions"]);
}

#[test]
fn maintenance_windows_parse_and_names_are_unique() {
    let window = |name: &str| {
        format!(
            "[[maintenance]]\nname = \"{name}\"\nmatchers = [\"env = prod\"]\n\
             recurring = {{ at = \"02:00\", duration = \"1h\", timezone = \"Europe/Lisbon\" }}\n\n"
        )
    };
    let config = FileConfig::parse(&format!("{}{}", window("nightly"), window("weekly"))).unwrap();
    let names: Vec<&str> = config.maintenance.iter().map(Window::name).collect();
    assert_eq!(names, ["nightly", "weekly"]);
    let summary = settings(&[]).summary(&config);
    assert!(summary.contains("maintenance = nightly, weekly\n"), "{summary}");

    let err =
        FileConfig::parse(&format!("{}{}", window("nightly"), window("nightly"))).unwrap_err();
    assert!(err.contains("maintenance window name `nightly` is used more than once"), "{err}");
    let err = FileConfig::parse("[[maintenance]]\nname = \"x\"\n").unwrap_err();
    assert!(err.contains("exactly one of"), "{err}");
}

#[test]
fn a_rejected_value_is_not_quoted_in_the_error() {
    let db = "[[monitor]]\nname = \"db\"\ninterval = \"30s\"\n\
              check = { postgres = { url = \"mysql://u:hunter2@db/app\" } }\n";
    let hook =
        "[[receiver]]\nname = \"r\"\nwebhook = { url = \"https://bot:s3cret@/T0K3N?key=k3y\" }\n";
    for (toml, secrets) in [(db, &["hunter2"][..]), (hook, &["s3cret", "T0K3N", "k3y"][..])] {
        let err = FileConfig::parse(toml).unwrap_err();
        assert!(err.contains("line "), "{err}");
        for secret in secrets {
            assert!(!err.contains(secret), "{err}");
        }
    }
}

#[test]
fn the_backup_count_is_parsed_and_zero_is_refused() {
    let parse = |flag: &str| <Settings as clap::Parser>::try_parse_from(["valycheck", flag]);
    assert_eq!(parse("--backup-keep=3").unwrap().backup.backup_keep.get(), 3);
    assert!(parse("--backup-keep=0").is_err());
}

#[test]
fn the_backup_interval_is_at_least_a_minute() {
    assert_eq!("1m".parse::<Every>().unwrap().as_duration(), Duration::from_mins(1));
    assert_eq!("1d".parse::<Every>().unwrap().to_string(), "1d");
    for bad in ["59s", "0s", "-1h", "often"] {
        assert!(bad.parse::<Every>().is_err(), "{bad}");
    }
}
