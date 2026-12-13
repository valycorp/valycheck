//! The monitor form: its fields as typed, read from a submitted form or from
//! a stored monitor, and parsed into a [`Monitor`] with the same rules as
//! `valycheck.toml`.
//!
//! Each field is kept as the text the admin typed, so a form that fails to
//! parse is shown again as it was sent. Parsing goes through the core types
//! themselves ([`Interval`], [`StatusRange`], [`NonZero<u8>`], the serde names of
//! the enums) and their constructors, then [`Monitor::new`], so the form accepts
//! what the file accepts.

use std::collections::BTreeMap;
use std::fmt;
use std::net::SocketAddr;
use std::num::NonZero;
use std::str::FromStr;

use serde::Serialize;
use serde::de::DeserializeOwned;
use valycheck_core::{
    Assertion, Check, Cmp, DatabaseCheck, DatabaseKind, DnsCheck, FollowRedirects, HttpCheck,
    Interval, Labels, Monitor, MonitorId, MonitorParts, PingCheck, PostgresCheck, PushCheck,
    RecordType, RedisCheck, RuleError, SmtpCheck, SmtpSecurity, SmtpTls, Source, StatusRange,
    TcpCheck, TlsPolicy, WebSocketCheck,
};
use valycheck_core::{
    ContainerName, DockerCheck, DockerHost, JsonPointer, MqttCheck, MqttSubscription, Oid,
    SnmpCheck, SnmpExpect,
};

/// A check kind: which form is shown and which check it parses into.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Kind {
    /// [`Check::Http`].
    #[default]
    Http,
    /// [`Check::Tcp`].
    Tcp,
    /// [`Check::Dns`].
    Dns,
    /// [`Check::Ping`].
    Ping,
    /// [`Check::Push`].
    Push,
    /// [`Check::Postgres`].
    Postgres,
    /// [`Check::Mysql`].
    Mysql,
    /// [`Check::Redis`].
    Redis,
    /// [`Check::Docker`].
    Docker,
    /// [`Check::Smtp`].
    Smtp,
    /// [`Check::Snmp`].
    Snmp,
    /// [`Check::Mqtt`].
    Mqtt,
    /// [`Check::WebSocket`].
    WebSocket,
}

impl Kind {
    /// Every kind, in the order the form offers them.
    pub(crate) const ALL: [Self; 13] = [
        Self::Http,
        Self::Tcp,
        Self::Dns,
        Self::Ping,
        Self::Push,
        Self::Postgres,
        Self::Mysql,
        Self::Redis,
        Self::Docker,
        Self::Smtp,
        Self::Snmp,
        Self::Mqtt,
        Self::WebSocket,
    ];

    /// The name in URLs and forms, as in `valycheck.toml` (`http`).
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Tcp => "tcp",
            Self::Dns => "dns",
            Self::Ping => "ping",
            Self::Push => "push",
            Self::Postgres => "postgres",
            Self::Mysql => "mysql",
            Self::Redis => "redis",
            Self::Docker => "docker",
            Self::Smtp => "smtp",
            Self::Snmp => "snmp",
            Self::Mqtt => "mqtt",
            Self::WebSocket => "websocket",
        }
    }

    /// The name shown to people.
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Http => "HTTP",
            Self::Tcp => "TCP",
            Self::Dns => "DNS",
            Self::Ping => "Ping",
            Self::Push => "Push",
            Self::Postgres => "PostgreSQL",
            Self::Mysql => "MySQL",
            Self::Redis => "Redis",
            Self::Docker => "Docker",
            Self::Smtp => "SMTP",
            Self::Snmp => "SNMP",
            Self::Mqtt => "MQTT",
            Self::WebSocket => "WebSocket",
        }
    }

    /// The kind named `name`, if any.
    pub(crate) fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == name)
    }

    /// The kind of `check`.
    pub(crate) const fn of(check: &Check) -> Self {
        match check {
            Check::Http(_) => Self::Http,
            Check::Tcp(_) => Self::Tcp,
            Check::Dns(_) => Self::Dns,
            Check::Ping(_) => Self::Ping,
            Check::Push(_) => Self::Push,
            Check::Postgres(_) => Self::Postgres,
            Check::Mysql(_) => Self::Mysql,
            Check::Redis(_) => Self::Redis,
            Check::Docker(_) => Self::Docker,
            Check::Smtp(_) => Self::Smtp,
            Check::Snmp(_) => Self::Snmp,
            Check::Mqtt(_) => Self::Mqtt,
            Check::WebSocket(_) => Self::WebSocket,
        }
    }
}

/// The assertion kinds, by their `valycheck.toml` key, with the label shown.
pub(crate) const ASSERTION_KINDS: [(&str, &str); 6] = [
    ("status", "Status is"),
    ("body_contains", "Body contains"),
    ("body_not_contains", "Body does not contain"),
    ("json_pointer", "JSON value at pointer"),
    ("response_time", "Responds within"),
    ("cert_expires_after", "Certificate valid for (days)"),
];

/// One row of the assertions editor. A row with no kind is ignored, which
/// is how a row is removed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct AssertionRow {
    /// A key of [`ASSERTION_KINDS`], or empty.
    pub kind: String,
    /// The JSON pointer, for `json_pointer` only.
    pub pointer: String,
    /// The comparison, for `json_pointer` only.
    pub op: String,
    /// The value: a status range, text, JSON, a duration or a day count.
    pub value: String,
}

/// The monitor form's fields, as typed. Only the fields of [`Self::kind`]
/// are read when parsing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MonitorForm {
    pub kind: Kind,
    pub name: String,
    pub interval: String,
    pub retries: String,
    /// `key=value`, one per line.
    pub labels: String,
    /// Whether the badges are public: the checkbox was sent.
    pub badges: bool,
    pub url: String,
    pub method: String,
    /// `Name: value`, one per line.
    pub headers: String,
    pub timeout: String,
    pub tls: String,
    /// Which redirects an HTTP check follows (`same_host`, `any_host`).
    pub follow_redirects: String,
    pub assertions: Vec<AssertionRow>,
    pub host: String,
    pub port: String,
    pub count: String,
    pub dns_name: String,
    pub record: String,
    pub resolver: String,
    /// One expected record per line.
    pub expected: String,
    pub grace: String,
    /// The SQL a database check runs.
    pub query: String,
    /// A Docker container name or id.
    pub container: String,
    /// A Docker host; blank for the default socket.
    pub docker_host: String,
    /// How an SMTP check secures its connection (`starttls`, `tls`, `none`).
    pub smtp_tls: String,
    /// The fewest days an SMTP server's certificate must be valid for.
    pub min_cert_days: String,
    /// An SNMP community string.
    pub community: String,
    /// An SNMP object identifier, dotted.
    pub oid: String,
    /// How an SNMP value compares with [`Self::snmp_value`].
    pub snmp_op: String,
    /// The value an SNMP value is compared with; blank accepts any value.
    pub snmp_value: String,
    /// An MQTT topic filter; blank to only connect.
    pub topic: String,
    /// Text an MQTT message must contain; blank for any.
    pub contains: String,
    /// The message a WebSocket check sends; blank for none.
    pub send: String,
    /// The text a WebSocket check's reply must contain; blank to await none.
    pub expect: String,
}

/// Why a form did not parse: one sentence naming the field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FormError(pub String);

impl fmt::Display for FormError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

type Parsed<T> = Result<T, FormError>;

fn error<T>(message: impl Into<String>) -> Parsed<T> {
    Err(FormError(message.into()))
}

impl MonitorForm {
    /// An empty form for a new monitor of `kind`, with the file's defaults
    /// filled in.
    pub(crate) fn new(kind: Kind) -> Self {
        Self {
            kind,
            interval: "1m".to_owned(),
            retries: "0".to_owned(),
            method: "GET".to_owned(),
            timeout: HttpCheck::DEFAULT_TIMEOUT.to_string(),
            tls: "verify".to_owned(),
            follow_redirects: variant_name(&FollowRedirects::default()),
            count: NonZero::<u8>::MIN.to_string(),
            record: "A".to_owned(),
            query: PostgresCheck::DEFAULT_QUERY.to_owned(),
            smtp_tls: variant_name(&SmtpTls::default()),
            community: SnmpCheck::DEFAULT_COMMUNITY.to_owned(),
            snmp_op: variant_name(&Cmp::default()),
            ..Self::default()
        }
    }

    /// The form as submitted, in field order. Each `assert_kind` starts an
    /// assertion row that the `assert_*` fields after it fill; unknown fields
    /// are ignored.
    ///
    /// # Errors
    ///
    /// When `kind` is missing or names no check kind.
    pub(crate) fn from_pairs(pairs: Vec<(String, String)>) -> Parsed<Self> {
        let mut form = Self::default();
        let mut kind = None;
        for (key, value) in pairs {
            let row = form.assertions.last_mut();
            match (key.as_str(), row) {
                ("kind", _) => kind = Some(value),
                ("badges", _) => form.badges = true,
                ("assert_kind", _) => {
                    form.assertions.push(AssertionRow { kind: value, ..AssertionRow::default() });
                }
                ("assert_pointer", Some(row)) => row.pointer = value,
                ("assert_op", Some(row)) => row.op = value,
                ("assert_value", Some(row)) => row.value = value,
                (key, _) => form.set(key, value),
            }
        }
        form.kind = match kind.as_deref().map(Kind::parse) {
            Some(Some(kind)) => kind,
            Some(None) => {
                let kinds = Kind::ALL.map(Kind::label).join(", ");
                return error(format!("Kind: choose one of {kinds}."));
            }
            None => return error("Kind: the form did not say which check it is."),
        };
        Ok(form)
    }

    /// Sets the text field named `key`; an unknown key is ignored.
    fn set(&mut self, key: &str, value: String) {
        let field = match key {
            "name" => &mut self.name,
            "interval" => &mut self.interval,
            "retries" => &mut self.retries,
            "labels" => &mut self.labels,
            "url" => &mut self.url,
            "method" => &mut self.method,
            "headers" => &mut self.headers,
            "timeout" => &mut self.timeout,
            "tls" => &mut self.tls,
            "follow_redirects" => &mut self.follow_redirects,
            "host" => &mut self.host,
            "port" => &mut self.port,
            "count" => &mut self.count,
            "dns_name" => &mut self.dns_name,
            "record" => &mut self.record,
            "resolver" => &mut self.resolver,
            "expected" => &mut self.expected,
            "grace" => &mut self.grace,
            "query" => &mut self.query,
            "container" => &mut self.container,
            "docker_host" => &mut self.docker_host,
            "community" => &mut self.community,
            "oid" => &mut self.oid,
            "snmp_op" => &mut self.snmp_op,
            "snmp_value" => &mut self.snmp_value,
            "topic" => &mut self.topic,
            "contains" => &mut self.contains,
            "send" => &mut self.send,
            "expect" => &mut self.expect,
            "smtp_tls" => &mut self.smtp_tls,
            "min_cert_days" => &mut self.min_cert_days,
            _ => return,
        };
        *field = value;
    }

    /// The form showing `monitor`.
    pub(crate) fn from_monitor(monitor: &Monitor) -> Self {
        let kind = Kind::of(&monitor.check);
        let mut form = Self {
            name: monitor.name().to_owned(),
            interval: monitor.interval().to_string(),
            retries: monitor.retries.to_string(),
            labels: lines(monitor.labels().iter().map(|(k, v)| format!("{k}={v}"))),
            badges: monitor.badges,
            ..Self::new(kind)
        };
        form.show_check(&monitor.check);
        form
    }

    /// Fills the fields of an HTTP check from it.
    fn show_http(&mut self, http: &HttpCheck) {
        http.url().clone_into(&mut self.url);
        self.method = variant_name(&http.method);
        self.headers = header_lines(http.headers());
        self.timeout = http.timeout.to_string();
        self.tls = variant_name(&http.tls);
        self.follow_redirects = variant_name(&http.follow_redirects);
        self.assertions = http.assertions.iter().map(row_of).collect();
    }

    /// Fills the fields of `check`'s kind from it.
    fn show_check(&mut self, check: &Check) {
        match check {
            Check::Http(http) => self.show_http(http),
            Check::Tcp(tcp) => {
                self.host = tcp.host.to_string();
                self.port = tcp.port.to_string();
            }
            Check::Dns(dns) => {
                self.dns_name = dns.name.to_string();
                self.record = variant_name(&dns.record);
                self.resolver = dns.resolver.map_or_default(|r| r.to_string());
                self.expected = lines(dns.expected.iter().cloned());
            }
            Check::Ping(ping) => {
                self.host = ping.host.to_string();
                self.count = ping.count.to_string();
            }
            Check::Push(push) => {
                self.grace = push.grace.map_or_default(|g| g.to_string());
            }
            Check::Postgres(db) => self.show_database(db),
            Check::Mysql(db) => self.show_database(db),
            Check::Redis(redis) => {
                redis.url().clone_into(&mut self.url);
                self.timeout = redis.timeout.to_string();
                self.tls = variant_name(&redis.tls);
            }
            Check::Docker(docker) => {
                self.container = docker.container.to_string();
                self.docker_host = docker.host.to_string();
            }
            Check::WebSocket(ws) => self.show_websocket(ws),
            Check::Mqtt(mqtt) => self.show_mqtt(mqtt),
            Check::Snmp(snmp) => self.show_snmp(snmp),
            Check::Smtp(smtp) => self.show_smtp(smtp),
        }
    }

    fn show_database<K: DatabaseKind>(&mut self, db: &DatabaseCheck<K>) {
        db.url().clone_into(&mut self.url);
        self.query.clone_from(&db.query);
        self.timeout = db.timeout.to_string();
    }

    fn show_websocket(&mut self, ws: &WebSocketCheck) {
        ws.url().clone_into(&mut self.url);
        self.headers = header_lines(ws.headers());
        self.send = ws.send.clone().unwrap_or_default();
        self.expect = ws.expect.clone().unwrap_or_default();
        self.timeout = ws.timeout.to_string();
        self.tls = variant_name(&ws.tls);
    }

    fn show_mqtt(&mut self, mqtt: &MqttCheck) {
        mqtt.url().clone_into(&mut self.url);
        let subscription = mqtt.subscription.as_ref();
        self.topic = subscription.map_or_default(|sub| sub.topic().to_owned());
        self.contains =
            subscription.and_then(MqttSubscription::contains).map_or_default(str::to_owned);
        self.timeout = mqtt.timeout.to_string();
        self.tls = variant_name(&mqtt.tls);
    }

    fn show_snmp(&mut self, snmp: &SnmpCheck) {
        self.host = snmp.host.to_string();
        self.port = snmp.port.to_string();
        self.community.clone_from(&snmp.community);
        self.oid = snmp.oid.to_string();
        if let Some(expect) = &snmp.expect {
            self.snmp_op = variant_name(&expect.op);
            self.snmp_value = expect.value.to_string();
        }
    }

    fn show_smtp(&mut self, smtp: &SmtpCheck) {
        self.host = smtp.host.to_string();
        self.port = smtp.port.map_or_default(|p| p.to_string());
        self.smtp_tls = variant_name(&smtp.security.tls());
        self.tls = variant_name(&smtp.security.certificate());
        self.min_cert_days = smtp.security.min_cert_days().map_or_default(|d| d.to_string());
        self.timeout = smtp.timeout.to_string();
    }

    /// The UI monitor `id` this form describes. A push check gets
    /// `push_token`, which the form never carries.
    ///
    /// # Errors
    ///
    /// The first field that does not parse, or the rule the monitor breaks.
    pub(crate) fn parse(&self, id: MonitorId, push_token: String) -> Parsed<Monitor> {
        let name = required("Name", &self.name)?.to_owned();
        let interval = duration("Interval", &self.interval)?;
        let retries = match self.retries.trim() {
            "" => 0,
            text => number("Retries", text, "a number from 0 to 255")?,
        };
        let labels: Labels = pairs("Labels", &self.labels, '=')?;
        let check = match self.kind {
            Kind::Http => Check::Http(self.http()?),
            Kind::Tcp => Check::Tcp(TcpCheck {
                host: parsed("Host", required("Host", &self.host)?)?,
                port: number("Port", required("Port", &self.port)?, "a number from 0 to 65535")?,
            }),
            Kind::Dns => Check::Dns(self.dns()?),
            Kind::Ping => Check::Ping(PingCheck {
                host: parsed("Host", required("Host", &self.host)?)?,
                count: match self.count.trim() {
                    "" => NonZero::<u8>::MIN,
                    text => number("Count", text, "a number from 1 to 255")?,
                },
            }),
            Kind::Push => Check::Push(self.push(push_token)?),
            Kind::Postgres => Check::Postgres(self.database()?),
            Kind::Mysql => Check::Mysql(self.database()?),
            Kind::Redis => Check::Redis(self.redis()?),
            Kind::Docker => Check::Docker(self.docker()?),
            Kind::Mqtt => Check::Mqtt(self.mqtt()?),
            Kind::WebSocket => Check::WebSocket(self.websocket()?),
            Kind::Snmp => Check::Snmp(self.snmp()?),
            Kind::Smtp => Check::Smtp(self.smtp()?),
        };
        let badges = self.badges;
        let parts =
            MonitorParts { id, name, interval, retries, labels, source: Source::Ui, badges, check };
        Monitor::new(parts).map_err(|rule| rule_error(&rule))
    }

    fn http(&self) -> Parsed<HttpCheck> {
        let assertions = self
            .assertions
            .iter()
            .enumerate()
            .filter(|(_, row)| !row.kind.trim().is_empty())
            .map(|(i, row)| parse_row(i.saturating_add(1), row))
            .collect::<Parsed<_>>()?;
        let url = required("URL", &self.url)?.to_owned();
        let mut http = HttpCheck::new(url).map_err(|rule| rule_error(&rule))?;
        http.method = variant("Method", &self.method)?;
        http.set_headers(pairs("Headers", &self.headers, ':')?)
            .map_err(|rule| rule_error(&rule))?;
        http.timeout = optional(&self.timeout)
            .map_or(Ok(HttpCheck::DEFAULT_TIMEOUT), |t| duration("Timeout", t))?;
        http.tls = variant("TLS", &self.tls)?;
        http.follow_redirects = optional(&self.follow_redirects)
            .map(|f| variant("Redirects", f))
            .transpose()?
            .unwrap_or_default();
        http.assertions = assertions;
        Ok(http)
    }

    fn smtp(&self) -> Parsed<SmtpCheck> {
        let host = parsed("Host", required("Host", &self.host)?)?;
        let port = optional(&self.port)
            .map(|p| number("Port", p, "a number from 0 to 65535"))
            .transpose()?;
        let min_cert_days = optional(&self.min_cert_days)
            .map(|d| number("Certificate valid for", d, "a number of days"))
            .transpose()?;
        let tls = optional(&self.smtp_tls)
            .map(|t| variant::<SmtpTls>("TLS", t))
            .transpose()?
            .unwrap_or_default();
        let certificate = optional(&self.tls)
            .map(|t| variant::<TlsPolicy>("Certificate", t))
            .transpose()?
            .unwrap_or_default();
        let security =
            SmtpSecurity::new(tls, certificate, min_cert_days).map_err(|rule| rule_error(&rule))?;
        let timeout = optional(&self.timeout)
            .map_or(Ok(SmtpCheck::DEFAULT_TIMEOUT), |t| duration("Timeout", t))?;
        Ok(SmtpCheck { host, port, security, timeout })
    }

    fn docker(&self) -> Parsed<DockerCheck> {
        Ok(DockerCheck {
            container: parsed::<ContainerName>(
                "Container",
                required("Container", &self.container)?,
            )?,
            host: optional(&self.docker_host)
                .map(|h| parsed::<DockerHost>("Docker host", h))
                .transpose()?
                .unwrap_or_default(),
        })
    }

    fn mqtt(&self) -> Parsed<MqttCheck> {
        let url = required("URL", &self.url)?.to_owned();
        // Spaces are significant in topics and payloads: kept as typed.
        let subscription =
            MqttSubscription::from_parts(verbatim(&self.topic), verbatim(&self.contains))
                .map_err(|rule| rule_error(&rule))?;
        let mut mqtt = MqttCheck::new(url).map_err(|rule| rule_error(&rule))?;
        mqtt.subscription = subscription;
        mqtt.timeout = optional(&self.timeout)
            .map_or(Ok(MqttCheck::DEFAULT_TIMEOUT), |t| duration("Timeout", t))?;
        mqtt.tls = variant("TLS", &self.tls)?;
        Ok(mqtt)
    }

    fn websocket(&self) -> Parsed<WebSocketCheck> {
        // Blank is absent; anything else is kept as typed, spaces included.
        let text = |value: &str| optional(value).map(|_| value.to_owned());
        let url = required("URL", &self.url)?.to_owned();
        let headers = pairs("Headers", &self.headers, ':')?;
        let mut ws = WebSocketCheck::new(url, headers).map_err(|rule| rule_error(&rule))?;
        ws.send = text(&self.send);
        ws.expect = text(&self.expect);
        ws.timeout = optional(&self.timeout)
            .map_or(Ok(WebSocketCheck::DEFAULT_TIMEOUT), |t| duration("Timeout", t))?;
        ws.tls = variant("TLS", &self.tls)?;
        Ok(ws)
    }

    fn push(&self, token: String) -> Parsed<PushCheck> {
        let mut push = PushCheck::new(token).map_err(|rule| rule_error(&rule))?;
        push.grace = optional(&self.grace).map(|g| duration("Grace", g)).transpose()?;
        Ok(push)
    }

    fn database<K: DatabaseKind>(&self) -> Parsed<DatabaseCheck<K>> {
        let url = required("URL", &self.url)?.to_owned();
        let mut db = DatabaseCheck::new(url).map_err(|rule| rule_error(&rule))?;
        if let Some(query) = optional(&self.query) {
            query.clone_into(&mut db.query);
        }
        db.timeout = self.database_timeout()?;
        Ok(db)
    }

    fn redis(&self) -> Parsed<RedisCheck> {
        let url = required("URL", &self.url)?.to_owned();
        let mut redis = RedisCheck::new(url).map_err(|rule| rule_error(&rule))?;
        redis.timeout = self.database_timeout()?;
        redis.tls = variant("TLS", &self.tls)?;
        Ok(redis)
    }

    fn database_timeout(&self) -> Parsed<Interval> {
        optional(&self.timeout)
            .map_or(Ok(PostgresCheck::DEFAULT_TIMEOUT), |t| duration("Timeout", t))
    }

    fn snmp(&self) -> Parsed<SnmpCheck> {
        Ok(SnmpCheck {
            host: parsed("Host", required("Host", &self.host)?)?,
            port: optional(&self.port).map_or(Ok(SnmpCheck::DEFAULT_PORT), |port| {
                number("Port", port, "a number from 0 to 65535")
            })?,
            // Spaces are part of an SNMP community, so it is kept as typed.
            community: {
                required("Community", &self.community)?;
                self.community.clone()
            },
            oid: parsed::<Oid>("OID", required("OID", &self.oid)?)?,
            expect: optional(&self.snmp_value)
                .map(|value| {
                    Ok(SnmpExpect {
                        op: match self.snmp_op.trim() {
                            "" => Cmp::default(),
                            op => variant("Comparison", op)?,
                        },
                        value: json_or_text(value),
                    })
                })
                .transpose()?,
        })
    }

    fn dns(&self) -> Parsed<DnsCheck> {
        Ok(DnsCheck {
            name: parsed("Name to look up", required("Name to look up", &self.dns_name)?)?,
            record: match self.record.trim() {
                "" => RecordType::default(),
                record => variant("Record type", record)?,
            },
            resolver: optional(&self.resolver)
                .map(|r| number::<SocketAddr>("Resolver", r, "an address such as 1.1.1.1:53"))
                .transpose()?,
            expected: non_blank_lines(&self.expected).map(str::to_owned).collect(),
        })
    }
}

/// The row showing `assertion`.
fn row_of(assertion: &Assertion) -> AssertionRow {
    let row = |kind: &str, value: String| AssertionRow {
        kind: kind.to_owned(),
        value,
        ..AssertionRow::default()
    };
    match assertion {
        Assertion::Status(range) => row("status", range.to_string()),
        Assertion::BodyContains(text) => row("body_contains", text.clone()),
        Assertion::BodyNotContains(text) => row("body_not_contains", text.clone()),
        Assertion::JsonPointer { pointer, op, value } => AssertionRow {
            pointer: pointer.to_string(),
            op: variant_name(op),
            ..row("json_pointer", value.to_string())
        },
        Assertion::ResponseTime { max } => row("response_time", max.to_string()),
        Assertion::CertExpiresAfter { days } => row("cert_expires_after", days.to_string()),
    }
}

/// Assertion `n` (counted from one, as the editor shows it) from `row`.
fn parse_row(n: usize, row: &AssertionRow) -> Parsed<Assertion> {
    let label = format!("Assertion {n}");
    let value = row.value.trim();
    Ok(match row.kind.trim() {
        "status" => Assertion::Status(
            value.parse::<StatusRange>().map_err(|e| FormError(format!("{label}: {e}")))?,
        ),
        "body_contains" => Assertion::BodyContains(row.value.clone()),
        "body_not_contains" => Assertion::BodyNotContains(row.value.clone()),
        "json_pointer" => Assertion::JsonPointer {
            pointer: parsed::<JsonPointer>(&label, &row.pointer)?,
            op: match row.op.trim() {
                "" => Cmp::default(),
                op => variant(&label, op)?,
            },
            value: json_or_text(value),
        },
        "response_time" => Assertion::ResponseTime { max: duration(&label, value)? },
        "cert_expires_after" => {
            Assertion::CertExpiresAfter { days: number(&label, value, "a number of days")? }
        }
        other => return error(format!("{label}: `{other}` is not an assertion kind.")),
    })
}

/// JSON when it parses (`3`, `true`, `"ok"`), else the text as a string.
fn json_or_text(value: &str) -> serde_json::Value {
    serde_json::from_str(value).unwrap_or_else(|_| serde_json::Value::String(value.to_owned()))
}

/// `value` trimmed, or an error naming `label` when it is blank.
fn required<'a>(label: &str, value: &'a str) -> Parsed<&'a str> {
    match value.trim() {
        "" => error(format!("{label} is required.")),
        value => Ok(value),
    }
}

/// `value` trimmed, or `None` when blank.
fn optional(value: &str) -> Option<&str> {
    Some(value.trim()).filter(|v| !v.is_empty())
}

/// `value` as typed, spaces included, unless it is blank.
fn verbatim(value: &str) -> Option<String> {
    Some(value).filter(|v| !v.trim().is_empty()).map(str::to_owned)
}

fn duration(label: &str, value: &str) -> Parsed<Interval> {
    value.trim().parse().map_err(|e| FormError(format!("{label}: {e}")))
}

/// `value` parsed by `T`'s own `FromStr`, whose error says what is wrong.
fn parsed<T: FromStr<Err: fmt::Display>>(label: &str, value: &str) -> Parsed<T> {
    value.trim().parse().map_err(|e| FormError(format!("{label}: {e}")))
}

fn number<T: FromStr>(label: &str, value: &str, expected: &str) -> Parsed<T> {
    let value = value.trim();
    value.parse().or_else(|_| error(format!("{label}: `{value}` is not {expected}.")))
}

/// The enum variant spelt `name` in `valycheck.toml`.
fn variant<T: DeserializeOwned>(label: &str, name: &str) -> Parsed<T> {
    let name = name.trim();
    serde_json::from_value(serde_json::Value::String(name.to_owned()))
        .or_else(|_| error(format!("{label}: `{name}` is not one of the choices.")))
}

/// How `value`, a unit enum variant, is spelt in `valycheck.toml`.
pub(crate) fn variant_name<T: Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(name)) => name,
        _ => String::new(),
    }
}

fn non_blank_lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().map(str::trim).filter(|line| !line.is_empty())
}

fn lines(items: impl Iterator<Item = String>) -> String {
    items.collect::<Vec<_>>().join("\n")
}

/// `headers` as the form shows them: one `Name: value` per line.
fn header_lines(headers: &BTreeMap<String, String>) -> String {
    lines(headers.iter().map(|(k, v)| format!("{k}: {v}")))
}

/// One `key<separator>value` pair per line; a key may appear once.
fn pairs(label: &str, text: &str, separator: char) -> Parsed<BTreeMap<String, String>> {
    let mut map = BTreeMap::new();
    for line in non_blank_lines(text) {
        let Some((key, value)) = line.split_once(separator) else {
            return error(format!("{label}: `{line}` needs the form key{separator}value."));
        };
        let key = key.trim();
        if key.is_empty() {
            return error(format!("{label}: `{line}` has no name before {separator}."));
        }
        if map.insert(key.to_owned(), value.trim().to_owned()).is_some() {
            return error(format!("{label}: `{key}` is given more than once."));
        }
    }
    Ok(map)
}

/// The form error for a rule the monitor breaks, as a sentence.
fn rule_error(rule: &RuleError) -> FormError {
    FormError(sentence(&rule.to_string()))
}

/// `text` as a sentence: a capital first letter and a full stop.
fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    let first = chars.next().map_or_default(|c| c.to_uppercase().collect::<String>());
    format!("{first}{}.", chars.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(key: &str, value: &str) -> (String, String) {
        (key.to_owned(), value.to_owned())
    }

    fn id() -> MonitorId {
        MonitorId::new("ui-1")
    }

    fn monitor(check: Check) -> Monitor {
        Monitor::new(MonitorParts {
            id: id(),
            name: "api".to_owned(),
            interval: "30s".parse().unwrap(),
            retries: 2,
            labels: Labels::from([("env".to_owned(), "prod".to_owned())]),
            source: Source::Ui,
            badges: true,
            check,
        })
        .unwrap()
    }

    fn check(toml: &str) -> Check {
        toml::from_str(toml).unwrap()
    }

    /// An HTTP check with every optional field set.
    fn full_http() -> Check {
        check(
            r#"
[http]
url = "https://example.com"
method = "POST"
headers = { Accept = "text/html", "X-Token" = "a:b" }
timeout = "5s"
tls = "insecure"
follow_redirects = "any_host"
assert = [
  { status = "200-204" },
  { body_contains = " ok " },
  { body_not_contains = "error" },
  { json_pointer = { pointer = "/status", value = "ok" } },
  { json_pointer = { pointer = "/count", op = "ge", value = 3 } },
  { response_time = { max = "500ms" } },
  { cert_expires_after = { days = 14 } },
]
"#,
        )
    }

    /// One monitor of every kind, every optional field set.
    fn every_kind() -> Vec<Monitor> {
        let checks = [
            full_http(),
            check(r#"tcp = { host = "db", port = 5432 }"#),
            check(
                r#"dns = { name = "example.com", record = "AAAA", resolver = "1.1.1.1:53", expected = ["::1", "::2"] }"#,
            ),
            check(r#"ping = { host = "10.0.0.1", count = 3 }"#),
            check(r#"push = { token = "t0k3n-0123456789abcdef", grace = "5m" }"#),
            check(
                r#"postgres = { url = "postgres://u:p@db/app", query = "SELECT 2", timeout = "3s" }"#,
            ),
            check(r#"mysql = { url = "mysql://u:p@db/app" }"#),
            check(r#"redis = { url = "redis://:p@cache/1", timeout = "2s" }"#),
            check(r#"redis = { url = "rediss://cache", tls = "insecure" }"#),
            check(r#"docker = { container = "web", host = "tcp://127.0.0.1:2375" }"#),
            check(
                r#"smtp = { host = "mail.example.com", port = 2525, tls = "tls", certificate = "insecure", min_cert_days = 14, timeout = "5s" }"#,
            ),
            check(r#"smtp = { host = "mx.example.com", tls = "none" }"#),
            check(
                r#"snmp = { host = "switch", port = 1161, community = "c0mm", oid = "1.3.6.1.2.1.2.2.1.8.1", expect = { op = "le", value = 2 } }"#,
            ),
            check(
                r#"snmp = { host = "switch", oid = "1.3.6.1.2.1.1.5.0", expect = { value = "core-sw1" } }"#,
            ),
            check(r#"snmp = { host = "switch", oid = "1.3.6.1.2.1.1.3.0" }"#),
            check(
                r#"mqtt = { url = "mqtt://u:p@broker", topic = "a/+", contains = "on", timeout = "2s" }"#,
            ),
            check(r#"mqtt = { url = "mqtt://broker" }"#),
            check(r#"mqtt = { url = "mqtts://broker", tls = "insecure" }"#),
            check(
                r#"websocket = { url = "wss://h/ws", send = "ping", expect = "pong", timeout = "3s", tls = "insecure" }"#,
            ),
            check(
                r#"websocket = { url = "ws://h/ws", headers = { Authorization = "Bearer t0k:en", "X-Probe" = "1" } }"#,
            ),
        ];
        checks.into_iter().map(monitor).collect()
    }

    fn parse(form: &MonitorForm) -> Parsed<Monitor> {
        form.parse(id(), "t0k3n-0123456789abcdef".to_owned())
    }

    #[test]
    fn every_kind_round_trips_through_the_form() {
        for monitor in every_kind() {
            assert_eq!(parse(&MonitorForm::from_monitor(&monitor)), Ok(monitor));
        }
    }

    #[test]
    fn a_new_form_parses_with_the_file_defaults() {
        let mut form = MonitorForm::new(Kind::Http);
        form.name = "web".to_owned();
        form.url = "https://example.com".to_owned();
        let parsed = parse(&form).unwrap();
        assert_eq!(parsed.check, check(r#"http = { url = "https://example.com" }"#));
        assert_eq!(parsed.interval(), "1m".parse().unwrap());
        assert_eq!(parsed.retries, 0);

        let mut ping = MonitorForm::new(Kind::Ping);
        ping.name = "p".to_owned();
        ping.host = "h".to_owned();
        ping.count = String::new();
        assert_eq!(parse(&ping).unwrap().check, check(r#"ping = { host = "h" }"#));
    }

    #[test]
    fn a_json_pointer_without_a_leading_slash_is_refused() {
        let form = |pointer: &str| {
            MonitorForm::from_pairs(vec![
                pair("kind", "http"),
                pair("name", "web"),
                pair("interval", "30s"),
                pair("url", "https://example.com"),
                pair("method", "GET"),
                pair("tls", "verify"),
                pair("assert_kind", "json_pointer"),
                pair("assert_pointer", pointer),
                pair("assert_value", "ok"),
            ])
            .unwrap()
        };
        let err = parse(&form("status")).unwrap_err().0;
        assert!(err.starts_with("Assertion 1: invalid JSON pointer `status`"), "{err}");
        assert!(err.contains("expected a JSON pointer such as"), "{err}");
        let Check::Http(http) = parse(&form(" /status ")).unwrap().check else {
            panic!("not http")
        };
        let Assertion::JsonPointer { pointer, .. } = &http.assertions[0] else {
            panic!("not a pointer: {:?}", http.assertions)
        };
        assert_eq!(pointer.as_str(), "/status");
    }

    #[test]
    fn repeated_assertion_fields_make_rows_and_blank_rows_are_dropped() {
        let form = MonitorForm::from_pairs(vec![
            pair("kind", "http"),
            pair("name", "web"),
            pair("interval", "30s"),
            pair("url", "https://example.com"),
            pair("method", "GET"),
            pair("tls", "verify"),
            pair("assert_kind", "status"),
            pair("assert_pointer", ""),
            pair("assert_op", "eq"),
            pair("assert_value", "2xx"),
            pair("assert_kind", ""),
            pair("assert_value", "ignored"),
            pair("assert_kind", "json_pointer"),
            pair("assert_pointer", "/up"),
            pair("assert_op", "ne"),
            pair("assert_value", "false"),
            pair("unknown", "x"),
        ])
        .unwrap();
        assert_eq!(form.assertions.len(), 3);
        let Check::Http(http) = parse(&form).unwrap().check else { panic!("not http") };
        assert_eq!(
            http.assertions,
            [
                Assertion::Status("2xx".parse().unwrap()),
                Assertion::JsonPointer {
                    pointer: "/up".parse().unwrap(),
                    op: Cmp::Ne,
                    value: serde_json::Value::Bool(false),
                },
            ]
        );
    }

    #[test]
    fn badges_are_public_only_when_the_checkbox_is_sent() {
        let fields = || {
            let pairs = [
                ("kind", "tcp"),
                ("name", "db"),
                ("interval", "30s"),
                ("host", "db"),
                ("port", "1"),
            ];
            pairs.map(|(key, value)| pair(key, value)).to_vec()
        };
        let off = MonitorForm::from_pairs(fields()).unwrap();
        assert!(!parse(&off).unwrap().badges);
        let mut checked = fields();
        checked.push(pair("badges", "on"));
        assert!(parse(&MonitorForm::from_pairs(checked).unwrap()).unwrap().badges);
    }

    #[test]
    fn a_missing_or_unknown_kind_is_an_error() {
        assert!(MonitorForm::from_pairs(vec![pair("name", "x")]).is_err());
        assert!(MonitorForm::from_pairs(vec![pair("kind", "gopher")]).is_err());
    }

    #[test]
    fn invalid_fields_name_the_field() {
        let base = MonitorForm::from_monitor(&every_kind().remove(0));
        type Change = fn(&mut MonitorForm);
        let cases: [(&str, Change); 12] = [
            ("Name is required.", |f| f.name = "  ".to_owned()),
            ("Interval: invalid duration `soon`", |f| f.interval = "soon".to_owned()),
            ("Interval 500ms is below the minimum of 1s.", |f| f.interval = "500ms".to_owned()),
            ("Retries: `300` is not a number", |f| f.retries = "300".to_owned()),
            ("Label `kind` is reserved", |f| f.labels = "kind=x".to_owned()),
            ("Labels: `env` is given more than once", |f| f.labels = "env=a\nenv=b".to_owned()),
            ("Labels: `env` needs the form key=value", |f| f.labels = "env".to_owned()),
            ("URL is required.", |f| f.url = String::new()),
            ("Method: `get` is not one of the choices", |f| f.method = "get".to_owned()),
            ("Assertion 1: invalid status range `2xy`", |f| {
                f.assertions[0].value = "2xy".to_owned();
            }),
            ("Assertion 6: invalid duration", |f| f.assertions[5].value = "fast".to_owned()),
            ("Assertion 7: `-1` is not a number of days", |f| {
                f.assertions[6].value = "-1".to_owned();
            }),
        ];
        for (message, change) in cases {
            let mut form = base.clone();
            change(&mut form);
            let err = parse(&form).unwrap_err();
            assert!(err.0.starts_with(message), "{message:?} vs {err}");
        }
    }

    #[test]
    fn websocket_fields_need_a_ws_url_and_keep_text_as_typed() {
        let mut ws = MonitorForm::new(Kind::WebSocket);
        ws.name = "socket".to_owned();
        ws.url = "https://h/ws".to_owned();
        let err = parse(&ws).unwrap_err().0;
        assert!(err.ends_with("must start with `ws://` or `wss://`."), "{err}");
        ws.url = "ws://h/ws".to_owned();
        ws.send = "  ".to_owned();
        assert_eq!(parse(&ws).unwrap().check, check(r#"websocket = { url = "ws://h/ws" }"#));
        ws.send = " ping ".to_owned();
        ws.expect = " pong ".to_owned();
        assert_eq!(
            parse(&ws).unwrap().check,
            check(r#"websocket = { url = "ws://h/ws", send = " ping ", expect = " pong " }"#)
        );

        ws.send.clear();
        ws.expect.clear();
        ws.headers = "Authorization: Bearer a:b\nX-Probe: 1".to_owned();
        assert_eq!(
            parse(&ws).unwrap().check,
            check(
                r#"websocket = { url = "ws://h/ws", headers = { Authorization = "Bearer a:b", "X-Probe" = "1" } }"#
            )
        );
        ws.headers = "Upgrade: h2c".to_owned();
        let err = parse(&ws).unwrap_err().0;
        assert!(err.ends_with("eader `Upgrade` is set by the WebSocket handshake."), "{err}");
        ws.headers = "no separator".to_owned();
        assert_eq!(parse(&ws).unwrap_err().0, "Headers: `no separator` needs the form key:value.");
    }

    #[test]
    fn invalid_fields_of_other_kinds_name_the_field() {
        let mut tcp = MonitorForm::new(Kind::Tcp);
        tcp.name = "db".to_owned();
        tcp.host = "db".to_owned();
        tcp.port = "70000".to_owned();
        assert_eq!(parse(&tcp).unwrap_err().0, "Port: `70000` is not a number from 0 to 65535.");

        let mut ping = MonitorForm::new(Kind::Ping);
        ping.name = "p".to_owned();
        ping.host = "h".to_owned();
        ping.count = "0".to_owned();
        assert_eq!(parse(&ping).unwrap_err().0, "Count: `0` is not a number from 1 to 255.");

        let mut dns = MonitorForm::new(Kind::Dns);
        dns.name = "d".to_owned();
        dns.dns_name = "example.com".to_owned();
        dns.resolver = "1.1.1.1".to_owned();
        let err = parse(&dns).unwrap_err().0;
        assert!(err.starts_with("Resolver: `1.1.1.1` is not"), "{err}");

        let mut pg = MonitorForm::new(Kind::Postgres);
        pg.name = "db".to_owned();
        assert_eq!(parse(&pg).unwrap_err().0, "URL is required.");
        pg.url = "mysql://u:pw@db/app".to_owned();
        let err = parse(&pg).unwrap_err().0;
        assert!(err.starts_with("URL `mysql://u:***@db/app` must start with"), "{err}");
        pg.url = "postgres://db/app".to_owned();
        pg.query = "  ".to_owned();
        let Check::Postgres(db) = parse(&pg).unwrap().check else { panic!("not postgres") };
        assert_eq!(db.query, "SELECT 1");

        let mut push = MonitorForm::new(Kind::Push);
        push.name = "cron".to_owned();
        push.grace = "0s".to_owned();
        assert!(parse(&push).unwrap_err().0.starts_with("Grace: invalid duration `0s`"));

        let mut docker = MonitorForm::new(Kind::Docker);
        docker.name = "c".to_owned();
        docker.container = "a/b".to_owned();
        let err = parse(&docker).unwrap_err().0;
        assert!(err.starts_with("Container: invalid container name `a/b`"), "{err}");
        docker.container = "web".to_owned();
        docker.docker_host = "/var/run/docker.sock".to_owned();
        let err = parse(&docker).unwrap_err().0;
        assert!(err.starts_with("Docker host: invalid Docker host"), "{err}");
        docker.docker_host = String::new();
        assert_eq!(parse(&docker).unwrap().check, check(r#"docker = { container = "web" }"#));
    }

    #[test]
    fn invalid_smtp_fields_name_the_field() {
        let mut smtp = MonitorForm::new(Kind::Smtp);
        smtp.name = "mail".to_owned();
        assert_eq!(parse(&smtp).unwrap_err().0, "Host is required.");
        smtp.host = "mail.example.com".to_owned();
        assert_eq!(
            parse(&smtp).unwrap().check,
            check(r#"smtp = { host = "mail.example.com" }"#),
            "a new form parses with the file's defaults"
        );
        smtp.min_cert_days = "soon".to_owned();
        let err = parse(&smtp).unwrap_err().0;
        assert_eq!(err, "Certificate valid for: `soon` is not a number of days.");
        smtp.min_cert_days = "14".to_owned();
        smtp.smtp_tls = "ssl".to_owned();
        assert_eq!(parse(&smtp).unwrap_err().0, "TLS: `ssl` is not one of the choices.");
        smtp.smtp_tls = "none".to_owned();
        let err = parse(&smtp).unwrap_err().0;
        assert_eq!(err, "A certificate expiry check (min_cert_days) needs TLS.");
    }

    #[test]
    fn invalid_snmp_fields_name_the_field() {
        let mut snmp = MonitorForm::new(Kind::Snmp);
        snmp.name = "sw".to_owned();
        snmp.host = "switch".to_owned();
        snmp.oid = "3.6.1".to_owned();
        let err = parse(&snmp).unwrap_err().0;
        assert!(err.starts_with("OID: invalid OID `3.6.1`"), "{err}");
        snmp.oid = "1.3.6.1.2.1.1.3.0".to_owned();
        snmp.port = "x".to_owned();
        assert_eq!(parse(&snmp).unwrap_err().0, "Port: `x` is not a number from 0 to 65535.");
        snmp.port = String::new();
        snmp.snmp_op = "ge".to_owned();
        assert_eq!(
            parse(&snmp).unwrap().check,
            check(r#"snmp = { host = "switch", oid = "1.3.6.1.2.1.1.3.0" }"#)
        );
        snmp.snmp_value = "100".to_owned();
        assert_eq!(
            parse(&snmp).unwrap().check,
            check(
                r#"snmp = { host = "switch", oid = "1.3.6.1.2.1.1.3.0", expect = { op = "ge", value = 100 } }"#
            )
        );
        snmp.snmp_op = "around".to_owned();
        let err = parse(&snmp).unwrap_err().0;
        assert!(err.starts_with("Comparison: `around` is not one of the choices"), "{err}");
        snmp.community = " ".to_owned();
        assert_eq!(parse(&snmp).unwrap_err().0, "Community is required.");
        snmp.snmp_op = "eq".to_owned();
        snmp.community = " s3cret ".to_owned();
        let monitor = parse(&snmp).unwrap();
        let Check::Snmp(parsed) = &monitor.check else { panic!("not snmp") };
        assert_eq!(parsed.community, " s3cret ");
        assert_eq!(parse(&MonitorForm::from_monitor(&monitor)), Ok(monitor));
    }

    #[test]
    fn mqtt_fields_follow_the_topic_rules() {
        let mut mqtt = MonitorForm::new(Kind::Mqtt);
        mqtt.name = "broker".to_owned();
        mqtt.url = "mqtt://broker".to_owned();
        mqtt.contains = "online".to_owned();
        let err = parse(&mqtt).unwrap_err().0;
        assert_eq!(err, "`contains` needs a `topic` to read messages from.");
        mqtt.topic = "a/#/b".to_owned();
        let err = parse(&mqtt).unwrap_err().0;
        assert!(err.starts_with("Topic `a/#/b` may hold `#` only"), "{err}");
        mqtt.topic = " home/door ".to_owned();
        mqtt.contains = " on ".to_owned();
        let Check::Mqtt(parsed) = parse(&mqtt).unwrap().check else { panic!("not mqtt") };
        let sub = parsed.subscription.unwrap();
        assert_eq!((sub.topic(), sub.contains()), (" home/door ", Some(" on ")));
        mqtt.topic = " ".to_owned();
        mqtt.contains = String::new();
        assert_eq!(parse(&mqtt).unwrap().check, check(r#"mqtt = { url = "mqtt://broker" }"#));
    }
}
