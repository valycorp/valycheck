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
    /// Hands `monitor`'s `transition` to the dispatcher.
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

    /// Resolves `monitor`'s open alert, if any, at `at`, returning once handled. For a
    /// monitor entering maintenance, paused or removed, which emit no transition: without
    /// this its alert would fire forever. Call before deleting a monitor, so the write lands first.
    ///
    /// # Errors
    ///
    /// [`Stopped`] when the dispatcher has stopped; a failed store write is logged, not returned.
    pub async fn resolve(&self, monitor: &MonitorId, at: Timestamp) -> Result<(), Stopped> {
        let (done, stored) = oneshot::channel();
        self.inputs.send(Input::Resolve(monitor.clone(), at, done)).await.map_err(|_| Stopped)?;
        stored.await.map_err(|_| Stopped)
    }

    /// Routes every alert by `routes` from now on, regrouping at once. A group whose route
    /// keeps its matchers and receiver keeps its send log, so is not notified again. Returns
    /// once regrouped, so the old routes flush nothing after.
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
