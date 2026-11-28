//! Domain types, the health state machine and rollup maths. Pure: no I/O.
//!
//! The configuration types ([`Monitor`], [`Check`], [`Assertion`]) deserialize
//! straight from `valycheck.toml` and reject unknown fields. The runtime types
//! ([`Health`], [`Outcome`], [`Beat`]) describe what a check found.
#![forbid(unsafe_code)]

mod assertion;
mod check;
mod health;
mod interval;
mod monitor;
mod parse;

pub use assertion::{Assertion, Cmp, StatusRange};
pub use check::{
    Check, DnsCheck, HttpCheck, Method, PingCheck, PushCheck, RecordType, TcpCheck, TlsPolicy,
};
pub use health::{Beat, Health, Outcome, Verdict};
pub use interval::Interval;
pub use monitor::{Labels, Monitor, MonitorId, Source};
pub use parse::ParseError;
