//! [`MonitorControl`]: how the web reaches the scheduler, which `crates/web` cannot name.

use std::fmt;
use std::pin::Pin;

use valycheck_core::{Monitor, MonitorId};

/// What a [`MonitorControl`] call returns, boxed for `dyn` use.
pub type ControlFuture<'a> =
    Pin<Box<dyn Future<Output = Result<(), SchedulerStopped>> + Send + 'a>>;

/// Starts, restarts and stops monitor tasks; each call only queues the change.
pub trait MonitorControl: fmt::Debug + Send + Sync + 'static {
    /// Starts `monitor`, which is already stored, or restarts it if it runs.
    fn add(&self, monitor: Monitor) -> ControlFuture<'_>;
    /// Restarts the monitor from its stored definition, or stops it when no longer stored.
    fn restart(&self, id: MonitorId) -> ControlFuture<'_>;
    /// Stops the monitor, stores it paused once its task ended (so no in-flight beat lands over
    /// the pause), and restarts it paused.
    fn pause(&self, id: MonitorId) -> ControlFuture<'_>;
    /// Stores the monitor up and restarts it, ordered after any queued [`pause`](Self::pause)
    /// so that pause cannot overwrite the resume.
    fn resume(&self, id: MonitorId) -> ControlFuture<'_>;
    /// Stops the monitor, resolving once its task has stopped so no later beat is stored.
    fn remove(&self, id: MonitorId) -> ControlFuture<'_>;
}

/// The implementor's error for a failed [`TestSender`](crate::TestSender) or [`MaintenanceControl`](crate::MaintenanceControl) call.
pub type ControlError = Box<dyn std::error::Error + Send + Sync + 'static>;

/// The scheduler has stopped; the stored change applies when valycheck next starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchedulerStopped;

impl fmt::Display for SchedulerStopped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the scheduler has stopped")
    }
}

impl std::error::Error for SchedulerStopped {}
