//! End-to-end tests: the real `valycheck` binary on an ephemeral port and a temporary data
//! directory, against fixture servers of every kind and the dashboard.
//!
//! Each test asserts through the stored beats and the logged transitions, then stops the
//! binary with SIGTERM, which must exit cleanly.

mod alerting;
mod binary;
mod dashboard;
mod fixtures;
mod harness;
mod kinds;
mod maintenance;
