//! The dispatcher's clock, and the tokio deadlines it sets.

use std::time::Duration;

use jiff::Timestamp;
use tokio::time::Instant;

use crate::group::later;

/// The dispatcher's wall-clock time.
///
/// Deadlines are tokio instants set from the wall-clock distance, so a clock
/// step moves one wake-up but the error does not accumulate.
#[derive(Debug, Clone, Copy)]
pub struct Clock(Source);

#[derive(Debug, Clone, Copy)]
enum Source {
    System,
    Tokio { origin: Timestamp, start: Instant },
}

impl Clock {
    /// A clock that reads `origin` now and then follows tokio's clock.
    #[must_use]
    pub fn starting_at(origin: Timestamp) -> Self {
        Self(Source::Tokio { origin, start: Instant::now() })
    }

    /// A clock that reads the system time.
    #[must_use]
    pub const fn system() -> Self {
        Self(Source::System)
    }

    /// The time now.
    #[must_use]
    pub fn now(&self) -> Timestamp {
        match self.0 {
            Source::System => Timestamp::now(),
            Source::Tokio { origin, start } => later(origin, start.elapsed()),
        }
    }

    /// The tokio instant at which the clock reads `at`; now for a past time.
    pub(super) fn instant(&self, at: Timestamp) -> Instant {
        let ahead = Duration::try_from(at.duration_since(self.now())).unwrap_or_default();
        deadline(Instant::now(), ahead)
    }
}

/// `now + ahead`, capped at a year past `now`, or `now` when even that overflows.
pub(super) fn deadline(now: Instant, ahead: Duration) -> Instant {
    now.checked_add(ahead)
        .or_else(|| now.checked_add(Duration::from_hours(24 * 365)))
        .unwrap_or(now)
}
