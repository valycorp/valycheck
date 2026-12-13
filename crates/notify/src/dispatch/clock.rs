//! The dispatcher's clock, and the tokio deadlines it sets.

use std::time::Duration;

use jiff::Timestamp;
use tokio::time::Instant;

use crate::group::later;

/// The dispatcher's wall-clock time.
///
/// [`Clock::system`] reads the system's wall clock on every call, so it
/// follows NTP steps and time lost while the host was suspended.
/// [`Clock::starting_at`] reads a fixed origin plus however far tokio's
/// clock has moved since, so under a paused tokio clock it moves only when
/// tokio's does; it is meant for tests.
///
/// Deadlines are tokio (monotonic) instants, computed from the wall-clock
/// distance at the moment they are set. A wall-clock step while the
/// dispatcher sleeps towards one moves the wake-up by the step; the next
/// wake-up reads the clock again, so the error does not accumulate.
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

    /// The tokio instant at which the clock reads `at`; now for a time in
    /// the past.
    pub(super) fn instant(&self, at: Timestamp) -> Instant {
        let ahead = Duration::try_from(at.duration_since(self.now())).unwrap_or_default();
        deadline(Instant::now(), ahead)
    }
}

/// The instant `ahead` of `now`; a year ahead when that is past the latest
/// instant the platform can hold, and `now` when even that is.
pub(super) fn deadline(now: Instant, ahead: Duration) -> Instant {
    now.checked_add(ahead)
        .or_else(|| now.checked_add(Duration::from_hours(24 * 365)))
        .unwrap_or(now)
}
