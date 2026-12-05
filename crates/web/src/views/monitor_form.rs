//! The monitor form: new and edit pages, one form per check kind, and the
//! assertions editor's row.
//!
//! The forms post as plain HTML forms (same-origin, so they pass the CSRF
//! check); htmx adds an assertion row in place and asks before a delete.

use std::fmt::Write as _;

use maud::{Markup, html};
use valycheck_core::{
    Cmp, FollowRedirects, Method, MonitorId, RecordType, SmtpTls, Source, TlsPolicy,
};

use super::{Flash, page};
use crate::manage::form::{ASSERTION_KINDS, AssertionRow, Kind, MonitorForm, variant_name};

/// Where the fragment with one more assertion row is served.
pub(crate) const ASSERTION_ROW_PATH: &str = "/monitors/new/assertion";

/// The path of the monitor `id`, its id percent-encoded as one segment
/// (a file monitor's id is its name, which may hold any character).
pub(crate) fn monitor_path(id: &MonitorId) -> String {
    let mut path = String::from("/monitors/");
    for byte in id.as_str().bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            path.push(char::from(byte));
        } else {
            let _ = write!(path, "%{byte:02X}");
        }
    }
    path
}

/// Where the badges of monitor `id` are: `/badge/<id>`, the id encoded as
/// one segment.
pub(crate) fn badge_path(id: &MonitorId) -> String {
    let path = monitor_path(id);
    format!("/badge{}", path.strip_prefix("/monitors").unwrap_or(&path))
}

/// A push monitor's URL, as the edit page shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PushUrl {
    /// The URL, or only its path when no base URL is set.
    pub url: String,
    /// Whether `url` starts with the base URL.
    pub absolute: bool,
}

/// What the edit page shows besides the form.
#[derive(Clone, Debug)]
pub(crate) struct Edit<'a> {
    pub id: &'a MonitorId,
    pub form: &'a MonitorForm,
    pub source: Source,
    pub paused: bool,
    pub push_url: Option<PushUrl>,
}

/// `GET /monitors/new`: a tab per check kind and the form of `form.kind`.
pub(crate) fn new_page(form: &MonitorForm, flash: Option<&Flash>) -> Markup {
    let content = html! {
        section.monitor-form {
            h1 { "New monitor" }
            nav.kind-tabs aria-label="Check kind" hx-boost="true" {
                @for kind in Kind::ALL {
                    a href={ "/monitors/new?kind=" (kind.as_str()) }
                        aria-current=[(kind == form.kind).then_some("page")] { (kind.label()) }
                }
            }
            form method="post" action="/monitors/new" {
                (fields(form, false))
                button.btn type="submit" { "Create monitor" }
            }
        }
    };
    page("New monitor", flash, &content)
}

/// `GET /monitors/{id}/edit`: the form, pause or resume, and delete. A file
/// monitor's form is read-only; it can be deleted only once it has left the
/// config file.
pub(crate) fn edit_page(edit: &Edit<'_>, flash: Option<&Flash>) -> Markup {
    let path = monitor_path(edit.id);
    let from_file = edit.source == Source::File;
    let title = format!("Edit {}", edit.form.name);
    let content = html! {
        section.monitor-form {
            h1 { (edit.form.name) }
            (status_note(edit))
            @if let Some(push) = &edit.push_url {
                section.push-url {
                    h2 { "Push URL" }
                    p { "Have the monitored job call this URL:" }
                    pre { code { (push.url) } }
                    @if !push.absolute {
                        p.hint { "Set VALYCHECK_BASE_URL to show the full URL." }
                    }
                }
            }
            @if edit.form.badges {
                (badges(edit.id))
            }
            @if from_file {
                (fields(edit.form, true))
            } @else {
                form method="post" action={ (path) "/edit" } {
                    (fields(edit.form, false))
                    button.btn type="submit" { "Save" }
                }
            }
            (actions(edit, &path))
        }
    };
    page(&title, flash, &content)
}

/// The monitor's public badges, each shown with its address.
fn badges(id: &MonitorId) -> Markup {
    let base = badge_path(id);
    let paths = ["status.svg", "uptime/24h.svg", "uptime/30d.svg", "response.svg"]
        .map(|file| format!("{base}/{file}"));
    html! {
        section.badges {
            h2 { "Badges" }
            p { "Public: anyone with these addresses can see them." }
            ul {
                @for path in &paths {
                    li { img src=(path) alt=""; " " code { (path) } }
                }
            }
        }
    }
}

/// Why the monitor cannot be edited or is not running, if either.
fn status_note(edit: &Edit<'_>) -> Markup {
    html! {
        @if edit.source == Source::File {
            p.note {
                @if edit.paused {
                    "This monitor is no longer in valycheck.toml. Its history is kept until \
                     you delete it."
                } @else {
                    "Managed by valycheck.toml: change it there and reload."
                }
            }
        } @else if edit.paused {
            p.note { "Paused: no checks run until it is resumed." }
        }
    }
}

/// Pause or resume (UI monitors only) and delete (UI monitors, and file
/// monitors that left the config).
fn actions(edit: &Edit<'_>, path: &str) -> Markup {
    let from_file = edit.source == Source::File;
    html! {
        div.monitor-actions {
            @if !from_file {
                @if edit.paused {
                    form method="post" action={ (path) "/resume" } {
                        button.btn type="submit" data-variant="outline" { "Resume" }
                    }
                } @else {
                    form method="post" action={ (path) "/pause" } {
                        button.btn type="submit" data-variant="outline" { "Pause" }
                    }
                }
            }
            @if !from_file || edit.paused {
                form method="post" action={ (path) "/delete" } hx-post={ (path) "/delete" }
                    hx-confirm={ "Delete " (edit.form.name) " and all its history?" } {
                    button.btn type="submit" data-variant="destructive" { "Delete" }
                }
            }
        }
    }
}

/// The fields of `form`: the common ones, then those of its kind.
fn fields(form: &MonitorForm, read_only: bool) -> Markup {
    html! {
        fieldset disabled[read_only] {
            input type="hidden" name="kind" value=(form.kind.as_str());
            (text("Name", "name", &form.name, None))
            (text("Interval", "interval", &form.interval, Some("Such as 30s, 5m or 1h.")))
            div.field {
                label for="retries" { "Retries" }
                input #retries type="number" name="retries" min="0" max="255" value=(form.retries);
                p { "Failures tolerated before the monitor is down." }
            }
            (textarea("Labels", "labels", &form.labels, "One key=value per line."))
            label.field data-orientation="horizontal" {
                input type="checkbox" name="badges" value="on" checked[form.badges];
                section {
                    span.label { "Public badges" }
                    p { "Serve this monitor's status, uptime and response badges to anyone." }
                }
            }
            @match form.kind {
                Kind::Http => (http_fields(form)),
                Kind::Tcp => {
                    (text("Host", "host", &form.host, None))
                    div.field {
                        label for="port" { "Port" }
                        input #port type="number" name="port" min="0" max="65535" value=(form.port)
                            required;
                    }
                }
                Kind::Dns => (dns_fields(form)),
                Kind::Ping => {
                    (text("Host", "host", &form.host, None))
                    div.field {
                        label for="count" { "Echo requests" }
                        input #count type="number" name="count" min="1" max="255" value=(form.count);
                    }
                }
                Kind::Push => {
                    (text("Grace", "grace", &form.grace,
                        Some("Extra time after the interval before a missing push counts; blank for none.")))
                }
                Kind::Postgres | Kind::Mysql | Kind::Redis => (database_fields(form)),
                Kind::Docker => (docker_fields(form)),
                Kind::Smtp => (smtp_fields(form)),
                Kind::Snmp => (snmp_fields(form)),
                Kind::Mqtt => (mqtt_fields(form)),
                Kind::WebSocket => (websocket_fields(form)),
            }
        }
    }
}

/// The fields of a DNS check.
fn dns_fields(form: &MonitorForm) -> Markup {
    let records = RECORDS.map(|r| {
        let name = variant_name(&r);
        (name.clone(), name)
    });
    html! {
        (text("Name to look up", "dns_name", &form.dns_name, None))
        (select("Record type", "record", &form.record, &records))
        (text("Resolver", "resolver", &form.resolver,
            Some("An ip:port such as 1.1.1.1:53; blank for the system resolver.")))
        (textarea("Expected records", "expected", &form.expected,
            "One per line; blank accepts any answer."))
    }
}

/// The fields of a Docker check.
fn docker_fields(form: &MonitorForm) -> Markup {
    html! {
        (text("Container", "container", &form.container, Some("Its name or id.")))
        (text("Docker host", "docker_host", &form.docker_host,
            Some("unix:///path/to/docker.sock or tcp://host:port; blank for unix:///var/run/docker.sock.")))
    }
}

/// The fields of an SNMP check: the agent, the community, the OID and the
/// value's expectation.
fn snmp_fields(form: &MonitorForm) -> Markup {
    let ops = OPS.map(|(op, label)| (variant_name(&op), label.to_owned()));
    html! {
        (text("Host", "host", &form.host, Some("The SNMP agent's host name or IP address.")))
        div.field {
            label for="port" { "Port" }
            input #port type="number" name="port" min="0" max="65535" value=(form.port)
                placeholder="161";
            p { "UDP; blank for 161." }
        }
        (text("Community", "community", &form.community,
            Some("SNMP v2c's community string, such as public.")))
        (text("OID", "oid", &form.oid, Some("Dotted, such as 1.3.6.1.2.1.1.3.0 (sysUpTime).")))
        (select("The value", "snmp_op", &form.snmp_op, &ops))
        (text("Expected value", "snmp_value", &form.snmp_value,
            Some("A number or text; blank accepts any value.")))
    }
}

/// The fields of an MQTT check: the broker URL, the optional topic and
/// payload text, and the timeout.
fn mqtt_fields(form: &MonitorForm) -> Markup {
    html! {
        (text("Broker URL", "url", &form.url,
            Some("Such as mqtt://user:password@host:1883, or mqtts:// for TLS (port 8883 by default).")))
        (text("Topic", "topic", &form.topic,
            Some("Wait for a message on this topic filter (a retained one counts); blank to only connect.")))
        (text("Message contains", "contains", &form.contains,
            Some("Text the message must contain; blank for any message. Needs a topic.")))
        (text("Timeout", "timeout", &form.timeout,
            Some("For connecting and waiting for the message together.")))
        (select("TLS", "tls", &form.tls, &certificate_choices()))
    }
}

/// The fields of a WebSocket check.
fn websocket_fields(form: &MonitorForm) -> Markup {
    html! {
        (text("URL", "url", &form.url, Some("Such as wss://example.com/socket.")))
        (textarea("Headers", "headers", &form.headers,
            "One Name: value per line, sent with the upgrade request."))
        (text("Send", "send", &form.send, Some("A text message sent once connected; blank for none.")))
        (text("Expect", "expect", &form.expect,
            Some("Text the first message back must contain; blank to await no reply.")))
        (text("Timeout", "timeout", &form.timeout,
            Some("For connecting, the handshake and the exchange together.")))
        (select("TLS", "tls", &form.tls, &certificate_choices()))
    }
}

/// The fields of an SMTP check. `tls` holds the certificate policy, as it
/// does for HTTP; `smtp_tls` how the connection is secured.
fn smtp_fields(form: &MonitorForm) -> Markup {
    let security = [
        (SmtpTls::Starttls, "STARTTLS (port 587 by default)"),
        (SmtpTls::Tls, "TLS from the start (port 465 by default)"),
        (SmtpTls::None, "None (port 25 by default)"),
    ]
    .map(|(tls, label)| (variant_name(&tls), label.to_owned()));
    html! {
        (text("Host", "host", &form.host, None))
        div.field {
            label for="port" { "Port" }
            input #port type="number" name="port" min="0" max="65535" value=(form.port);
            p { "Blank for the default of the TLS mode." }
        }
        (select("TLS", "smtp_tls", &form.smtp_tls, &security))
        (select("Certificate", "tls", &form.tls, &certificate_choices()))
        div.field {
            label for="min_cert_days" { "Certificate valid for (days)" }
            input #min_cert_days type="number" name="min_cert_days" min="0" max="65535"
                value=(form.min_cert_days);
            p { "Down when the certificate expires sooner; blank only records its expiry. Needs TLS." }
        }
        (text("Timeout", "timeout", &form.timeout, Some("For the whole conversation.")))
    }
}

/// The certificate policies, for the `tls` field of HTTP, SMTP, MQTT,
/// WebSocket and Redis checks.
fn certificate_choices() -> [(String, String); 2] {
    [
        (variant_name(&TlsPolicy::Verify), "Verify the certificate".to_owned()),
        (variant_name(&TlsPolicy::Insecure), "Accept any certificate".to_owned()),
    ]
}

/// A database check's fields: the connection URL, the query (not for
/// Redis, which sends `PING`) and the timeout.
fn database_fields(form: &MonitorForm) -> Markup {
    let (example, timeout) = match form.kind {
        Kind::Postgres => (
            "Such as postgres://user:password@host:5432/db?sslmode=require.",
            "For connecting and the query together.",
        ),
        Kind::Mysql => (
            "Such as mysql://user:password@host:3306/db?ssl-mode=required.",
            "For connecting and the query together.",
        ),
        _ => (
            "Such as redis://:password@host:6379/0, or rediss:// for TLS.",
            "For connecting, AUTH, SELECT and PING together.",
        ),
    };
    html! {
        (text("Connection URL", "url", &form.url, Some(example)))
        @if form.kind != Kind::Redis {
            (textarea("Query", "query", &form.query, "Run once connected; blank for SELECT 1."))
        }
        (text("Timeout", "timeout", &form.timeout, Some(timeout)))
        @if form.kind == Kind::Redis {
            (select("TLS", "tls", &form.tls, &certificate_choices()))
        }
    }
}

const METHODS: [Method; 7] = [
    Method::Get,
    Method::Head,
    Method::Post,
    Method::Put,
    Method::Patch,
    Method::Delete,
    Method::Options,
];

const RECORDS: [RecordType; 10] = [
    RecordType::A,
    RecordType::Aaaa,
    RecordType::Cname,
    RecordType::Mx,
    RecordType::Ns,
    RecordType::Txt,
    RecordType::Srv,
    RecordType::Caa,
    RecordType::Ptr,
    RecordType::Soa,
];

const OPS: [(Cmp, &str); 6] = [
    (Cmp::Eq, "equals"),
    (Cmp::Ne, "does not equal"),
    (Cmp::Lt, "is less than"),
    (Cmp::Le, "is at most"),
    (Cmp::Gt, "is greater than"),
    (Cmp::Ge, "is at least"),
];

fn http_fields(form: &MonitorForm) -> Markup {
    let methods = METHODS.map(|m| {
        let name = variant_name(&m);
        (name.clone(), name)
    });
    let tls = certificate_choices();
    let redirects = [
        (FollowRedirects::SameHost, "Only to the same host"),
        (FollowRedirects::AnyHost, "To any host, without the headers"),
    ]
    .map(|(follow, label)| (variant_name(&follow), label.to_owned()));
    html! {
        div.field {
            label for="url" { "URL" }
            input #url type="url" name="url" value=(form.url) required;
        }
        (select("Method", "method", &form.method, &methods))
        (textarea("Headers", "headers", &form.headers, "One Name: value per line."))
        (text("Timeout", "timeout", &form.timeout, None))
        (select("TLS", "tls", &form.tls, &tls))
        (select("Redirects", "follow_redirects", &form.follow_redirects, &redirects))
        p.hint { "At most 10, never from https to http. A redirect not followed is the response the assertions see. The headers above go only to the URL's host." }
        fieldset.assertions {
            legend { "Assertions" }
            p.hint { "All must hold. With none, the status must be 2xx. Clear a row's kind to remove it." }
            div #assertions {
                @for row in &form.assertions {
                    (assertion_row(row))
                }
                (assertion_row(&AssertionRow::default()))
            }
            button.btn type="button" data-variant="outline" hx-get=(ASSERTION_ROW_PATH)
                hx-target="#assertions" hx-swap="beforeend" { "Add assertion" }
        }
    }
}

/// One row of the assertions editor. Every row has every field, so the
/// submitted fields pair up by position.
pub(crate) fn assertion_row(row: &AssertionRow) -> Markup {
    let ops = OPS.map(|(op, label)| (variant_name(&op), label.to_owned()));
    html! {
        div.assertion {
            select.select name="assert_kind" aria-label="Assertion" {
                option value="" selected[row.kind.is_empty()] { "(none)" }
                @for (value, label) in ASSERTION_KINDS {
                    option value=(value) selected[row.kind == value] { (label) }
                }
            }
            input.input type="text" name="assert_pointer" value=(row.pointer)
                placeholder="/json/pointer" aria-label="JSON pointer (JSON assertions only)";
            select.select name="assert_op" aria-label="Comparison (JSON assertions only)" {
                @for (value, label) in &ops {
                    option value=(value) selected[&row.op == value] { (label) }
                }
            }
            input.input type="text" name="assert_value" value=(row.value)
                placeholder="2xx, text, JSON, 500ms or days" aria-label="Value";
        }
    }
}

fn text(label: &str, name: &str, value: &str, hint: Option<&str>) -> Markup {
    html! {
        div.field {
            label for=(name) { (label) }
            input id=(name) type="text" name=(name) value=(value);
            @if let Some(hint) = hint {
                p { (hint) }
            }
        }
    }
}

fn textarea(label: &str, name: &str, value: &str, hint: &str) -> Markup {
    html! {
        div.field {
            label for=(name) { (label) }
            textarea id=(name) name=(name) rows="3" { (value) }
            p { (hint) }
        }
    }
}

fn select(label: &str, name: &str, current: &str, choices: &[(String, String)]) -> Markup {
    html! {
        div.field {
            label for=(name) { (label) }
            select id=(name) class="select" name=(name) {
                @for (value, text) in choices {
                    option value=(value) selected[current == value] { (text) }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitor_paths_encode_the_id_as_one_segment() {
        assert_eq!(monitor_path(&MonitorId::new("ui-0a1b")), "/monitors/ui-0a1b");
        assert_eq!(monitor_path(&MonitorId::new("my api/v2")), "/monitors/my%20api%2Fv2");
        assert_eq!(monitor_path(&MonitorId::new("é")), "/monitors/%C3%A9");
    }

    #[test]
    fn badge_paths_keep_ids_that_start_with_monitors() {
        assert_eq!(badge_path(&MonitorId::new("api")), "/badge/api");
        assert_eq!(badge_path(&MonitorId::new("monitors")), "/badge/monitors");
        assert_eq!(badge_path(&MonitorId::new("monitorsx")), "/badge/monitorsx");
    }

    #[test]
    fn a_read_only_form_is_disabled_and_has_no_save_button() {
        let form = MonitorForm::new(Kind::Tcp);
        let id = MonitorId::new("db");
        let edit =
            Edit { id: &id, form: &form, source: Source::File, paused: false, push_url: None };
        let html = edit_page(&edit, None).into_string();
        assert!(html.contains("<fieldset disabled>"), "{html}");
        assert!(html.contains("Managed by valycheck.toml"), "{html}");
        assert!(!html.contains("Save"), "{html}");
        assert!(!html.contains("/delete"), "{html}");
        assert!(!html.contains("/pause"), "{html}");
    }

    #[test]
    fn a_database_query_keeps_its_line_breaks() {
        let mut form = MonitorForm::new(Kind::Postgres);
        form.query = "SELECT\n1".to_owned();
        let html = database_fields(&form).into_string();
        assert!(
            html.contains(
                r#"<textarea id="query" name="query" rows="3">SELECT
1</textarea>"#
            ),
            "{html}"
        );
    }
}
