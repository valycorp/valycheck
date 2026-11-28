use std::time::Duration;

use jiff::Timestamp;

use crate::MonitorId;

/// The state of a monitor, as the health state machine tracks it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Health {
    /// Checks pass.
    Up,
    /// Checks fail and the retries are used up.
    Down,
    /// A check failed and the monitor is retrying; `attempt` counts the
    /// failures so far.
    Pending {
        /// Consecutive failures so far, starting at one.
        attempt: u8,
    },
    /// In a maintenance window: checks run but do not alert.
    Maintenance,
    /// Paused by a user: no checks run.
    Paused,
}

/// Whether one check passed.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Verdict {
    /// The check passed.
    Up,
    /// The check failed.
    Down {
        /// Why, for people: `"connection refused"`, `"status 503 not in 2xx"`.
        reason: String,
    },
}

/// What one run of a check found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// Whether it passed.
    pub verdict: Verdict,
    /// How long the check took, when it measured one.
    pub latency: Option<Duration>,
    /// When the server's TLS certificate expires, for checks that saw one.
    pub cert_expires_at: Option<Timestamp>,
}

/// One recorded check of a monitor: what it found and the health that followed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Beat {
    /// The monitor checked.
    pub monitor: MonitorId,
    /// When the check ran.
    pub at: Timestamp,
    /// What it found.
    pub outcome: Outcome,
    /// The monitor's health after this beat.
    pub health: Health,
}
