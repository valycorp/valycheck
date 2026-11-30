//! End-to-end tests: the real `valycheck` binary on an ephemeral port with a
//! temporary data directory, checking fixture servers of every kind and
//! driving the dashboard as a browser would.
//!
//! Each test starts the binary with a `valycheck.toml` of 1-second monitors,
//! then asserts what it did through the store (the beats, read from the
//! binary's database file) and the event stream (the transitions it logs),
//! and finally stops it with SIGTERM, which must exit cleanly.

mod alerting;
mod binary;
mod dashboard;
mod fixtures;
mod harness;
mod kinds;
mod maintenance;
