//! How the web reaches the scheduler: [`MonitorControl`], which the binary
//! implements over its command channel. `crates/web` cannot name the
//! scheduler, so this trait is the whole contract.

use std::fmt;
use std::pin::Pin;

use valycheck_core::{Monitor, MonitorId};

/// What a [`MonitorControl`] call returns: boxed, so the trait can be used
/// as `dyn MonitorControl`.
pub type ControlFuture<'a> =
    Pin<Box<dyn Future<Output = Result<(), SchedulerStopped>> + Send + 'a>>;

/// Starts, restarts and stops monitor tasks after the web changed the store.
///
/// Each call only queues the change; the monitor's definition and health are
/// what the store holds when the scheduler applies it.
pub trait MonitorControl: fmt::Debug + Send + Sync + 'static {
    /// Starts `monitor`, which is already stored, or restarts it if it runs.
    fn add(&self, monitor: Monitor) -> ControlFuture<'_>;
    /// Restarts the monitor from its stored definition and health (a paused
    /// monitor then runs no checks), or stops it when it is no longer stored.
    fn restart(&self, id: MonitorId) -> ControlFuture<'_>;
    /// Stops the monitor, stores it [`Health::Paused`] once its task has
    /// ended, so that no beat still being stored lands over the pause, and
    /// restarts it paused.
    ///
    /// [`Health::Paused`]: valycheck_core::Health::Paused
    fn pause(&self, id: MonitorId) -> ControlFuture<'_>;
    /// Stores the monitor [`Health::Up`] and restarts it, in turn with any
    /// [`pause`](Self::pause) queued before it, so that pause cannot store
    /// [`Health::Paused`] over the resume.
    ///
    /// [`Health::Up`]: valycheck_core::Health::Up
    /// [`Health::Paused`]: valycheck_core::Health::Paused
    fn resume(&self, id: MonitorId) -> ControlFuture<'_>;
    /// Stops the monitor, resolving once its task has stopped, so that no
    /// beat of it is stored after.
    fn remove(&self, id: MonitorId) -> ControlFuture<'_>;
}

/// Why the binary could not do what a [`TestSender`](crate::TestSender) or
/// [`MaintenanceControl`](crate::MaintenanceControl) call asked: the
/// implementor's own error, boxed so it keeps its type and source chain.
/// The web shows and records it with `Display`.
pub type ControlError = Box<dyn std::error::Error + Send + Sync + 'static>;

/// The scheduler has stopped and takes no more changes. The store already
/// holds the change, so it applies when valycheck next starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchedulerStopped;

impl fmt::Display for SchedulerStopped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the scheduler has stopped")
    }
}

impl std::error::Error for SchedulerStopped {}
