//! The dispatcher's handle and the inputs it sends.

use jiff::Timestamp;
use tokio::sync::{mpsc, oneshot};
use valycheck_core::{Monitor, MonitorId, Transition};

use crate::RouteTree;

/// The dispatcher has stopped and takes no more input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stopped;

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the dispatcher has stopped")
    }
}

impl std::error::Error for Stopped {}

#[derive(Debug)]
pub(super) enum Input {
    Transition(Box<Monitor>, Transition),
    /// Answered once the alert is resolved and stored.
    Resolve(MonitorId, Timestamp, oneshot::Sender<()>),
    /// Answered once every alert is regrouped by the routes.
    Routes(RouteTree, oneshot::Sender<()>),
}

/// The cheap, cloneable side of the dispatcher.
#[derive(Debug, Clone)]
pub struct DispatchHandle {
    pub(super) inputs: mpsc::Sender<Input>,
}

impl DispatchHandle {
    /// Hands `monitor`'s `transition` to the dispatcher, which fires an
    /// alert on a transition to down and resolves the open one on a
    /// transition from down.
    ///
    /// # Errors
    ///
    /// [`Stopped`] when the dispatcher has stopped.
    pub async fn transition(
        &self,
        monitor: &Monitor,
        transition: Transition,
    ) -> Result<(), Stopped> {
        let input = Input::Transition(Box::new(monitor.clone()), transition);
        self.inputs.send(input).await.map_err(|_| Stopped)
    }

    /// Resolves `monitor`'s open alert, if any, at `at`, and returns once
    /// the dispatcher has handled it: the resolved alert is stored, or the
    /// store write failed and was logged, the alert then resolved in memory
    /// only (see [`AlertStore::save_alert`](super::AlertStore::save_alert)). For a monitor that enters maintenance,
    /// is paused or is removed: none of those emits a transition, and leaving
    /// them starts again from up, so without this its alert would fire
    /// forever. A monitor about to be deleted is resolved first, so the
    /// write lands before its alerts are deleted with it.
    ///
    /// # Errors
    ///
    /// [`Stopped`] when the dispatcher has stopped. A failed store write is
    /// not an error here: the dispatcher logs it and this returns `Ok`.
    pub async fn resolve(&self, monitor: &MonitorId, at: Timestamp) -> Result<(), Stopped> {
        let (done, stored) = oneshot::channel();
        self.inputs.send(Input::Resolve(monitor.clone(), at, done)).await.map_err(|_| Stopped)?;
        stored.await.map_err(|_| Stopped)
    }

    /// Routes every alert by `routes` from now on: the open alerts, and
    /// the resolved ones not yet notified, are regrouped at once. A group
    /// whose route keeps what it matches and where it sends keeps its
    /// notification log, so it is not notified again, whatever position the
    /// route moves to; a receiver that gains a group hears about it after
    /// the group's `group_wait`, counted from each alert's start. A receiver
    /// that loses a group is not told about it again, as Alertmanager does
    /// on a reload.
    ///
    /// Returns once the dispatcher has regrouped the alerts, so no group
    /// is flushed by the old routes from then on: a caller may retire what
    /// only the old routes sent to.
    ///
    /// # Errors
    ///
    /// [`Stopped`] when the dispatcher has stopped.
    pub async fn set_routes(&self, routes: RouteTree) -> Result<(), Stopped> {
        let (done, regrouped) = oneshot::channel();
        self.inputs.send(Input::Routes(routes, done)).await.map_err(|_| Stopped)?;
        regrouped.await.map_err(|_| Stopped)
    }
}
