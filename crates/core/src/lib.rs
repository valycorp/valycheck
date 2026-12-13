//! Domain types, the health state machine and rollup maths. Pure: no I/O.
//!
//! The configuration types ([`Monitor`], [`Check`], [`Assertion`]) deserialize
//! straight from `valycheck.toml` and reject unknown fields. The runtime types
//! ([`Health`], [`Outcome`], [`Beat`]) describe what a check found; [`step()`]
//! moves a monitor's health on each outcome, [`first_failure`] evaluates HTTP
//! assertions and [`Rollup`] aggregates beats for charts. The scheduler
//! broadcasts an [`Event`] for each state, beat and transition.
#![forbid(unsafe_code)]

mod assert;
mod assertion;
mod check;
mod event;
mod health;
mod interval;
mod monitor;
mod parse;
mod rollup;
mod rule;
mod step;

pub use assert::{DownReason, HttpResponse, cert_expires_after, first_failure};
pub use assertion::{Assertion, Cmp, JsonPointer, StatusRange};
pub use check::{
    Check, ContainerName, DEFAULT_TIMEOUT, DatabaseCheck, DatabaseKind, DnsCheck, DnsName,
    DockerCheck, DockerHost, FollowRedirects, Host, HttpCheck, Method, MqttCheck, MqttSubscription,
    Mysql, MysqlCheck, Oid, PingCheck, Postgres, PostgresCheck, PushCheck, RecordType, RedisCheck,
    SECRET_QUERY_KEYS, SmtpCheck, SmtpSecurity, SmtpTls, SnmpCheck, SnmpExpect, TcpAddress,
    TcpCheck, TlsPolicy, UnixSocket, WebSocketCheck, redact_url,
};
pub use event::Event;
pub use health::{Beat, Health, Outcome, Verdict};
pub use interval::Interval;
pub use monitor::{
    Labels, MIN_INTERVAL, Monitor, MonitorId, MonitorParts, RESERVED_LABELS, Source, check_labels,
    is_label_name, label_name,
};
pub use parse::ParseError;
pub use rollup::{LatencyHistogram, Rollup};
pub use rule::RuleError;
pub use step::{Transition, step};
