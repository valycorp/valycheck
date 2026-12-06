//! What the scheduler publishes while it checks monitors, for live views and
//! notifications.

use crate::{Beat, Health, MonitorId, Transition};

/// One thing that happened to a monitor, as the scheduler broadcasts it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// A monitor task started with this health (restored, or Up when new),
    /// or the monitor entered or left a maintenance window.
    State {
        /// The monitor.
        monitor: MonitorId,
        /// Its health.
        health: Health,
    },
    /// A check ran; the beat carries the health that followed.
    Beat(Beat),
    /// The beat just published changed the kind of the monitor's health.
    Transition {
        /// The monitor.
        monitor: MonitorId,
        /// The change.
        transition: Transition,
    },
}

impl Event {
    /// The monitor the event is about.
    #[must_use = "reading the monitor id has no effect on its own"]
    pub const fn monitor(&self) -> &MonitorId {
        match self {
            Self::State { monitor, .. } | Self::Transition { monitor, .. } => monitor,
            Self::Beat(beat) => &beat.monitor,
        }
    }
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;

    use super::*;
    use crate::{Outcome, Verdict};

    #[test]
    fn every_event_names_its_monitor() {
        let id = MonitorId::new("api");
        let at = Timestamp::UNIX_EPOCH;
        let outcome = Outcome { verdict: Verdict::Up, latency: None, cert_expires_at: None };
        let transition = Transition { from: Health::Up, to: Health::Down, at };
        for event in [
            Event::State { monitor: id.clone(), health: Health::Up },
            Event::Beat(Beat { monitor: id.clone(), at, outcome, health: Health::Up }),
            Event::Transition { monitor: id.clone(), transition },
        ] {
            assert_eq!(event.monitor(), &id);
        }
    }
}
