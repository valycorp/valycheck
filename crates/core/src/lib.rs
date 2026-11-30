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
mod step;

pub use assert::{AssertionFailure, HttpResponse, cert_expires_after, first_failure};
pub use assertion::{Assertion, Cmp, StatusRange};
pub use check::{
    Check, ContainerName, DatabaseCheck, DnsCheck, DockerCheck, DockerHost, HttpCheck, Method,
    MqttCheck, Oid, PingCheck, PushCheck, RecordType, RedisCheck, SmtpCheck, SmtpTls, SnmpCheck,
    SnmpExpect, TcpCheck, TlsPolicy, WebSocketCheck, redact_url,
};
pub use event::Event;
pub use health::{Beat, Health, Outcome, Verdict};
pub use interval::Interval;
pub use monitor::{
    Labels, MIN_INTERVAL, Monitor, MonitorId, RESERVED_LABELS, Source, check_labels, label_name,
};
pub use parse::ParseError;
pub use rollup::{LatencyHistogram, Rollup};
pub use step::{Transition, step};
