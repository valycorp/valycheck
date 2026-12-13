//! The web UI's [`MonitorControl`] over the scheduler's command channel,
//! and [`Control`], which also resolves a deleted monitor's open alert.

use valycheck_core::{Monitor, MonitorId};
use valycheck_web::{ControlFuture, MonitorControl, SchedulerStopped};

use crate::{
    app::Resolver,
    scheduler::{Command, Handle},
};

impl Handle {
    fn control(&self, command: Command) -> ControlFuture<'_> {
        Box::pin(async move { self.send(command).await.map(drop).map_err(|_| SchedulerStopped) })
    }
}

impl MonitorControl for Handle {
    fn add(&self, monitor: Monitor) -> ControlFuture<'_> {
        self.control(Command::Add(monitor))
    }

    fn restart(&self, id: MonitorId) -> ControlFuture<'_> {
        self.control(Command::Restart(id))
    }

    /// [`Command::Pause`], then a restart, which publishes the stored pause.
    fn pause(&self, id: MonitorId) -> ControlFuture<'_> {
        Box::pin(async move {
            self.control(Command::Pause(id.clone())).await?;
            self.control(Command::Restart(id)).await
        })
    }

    fn resume(&self, id: MonitorId) -> ControlFuture<'_> {
        self.control(Command::Resume(id))
    }

    /// Resolves once the monitor's task has stopped, so none of its beats is stored after.
    fn remove(&self, id: MonitorId) -> ControlFuture<'_> {
        Box::pin(async move {
            let queued = self.send(Command::Remove(id)).await.map_err(|_| SchedulerStopped)?;
            queued.wait().await.map_err(|_| SchedulerStopped)
        })
    }
}

/// The scheduler's control plus alerting, so a deleted monitor's open alert is resolved first.
#[derive(Debug, Clone)]
pub struct Control {
    scheduler: Handle,
    alerts: Resolver,
}

impl Control {
    /// Controls monitors through `scheduler`, resolving a removed one's alert through `alerts`.
    pub const fn new(scheduler: Handle, alerts: Resolver) -> Self {
        Self { scheduler, alerts }
    }

    pub const fn scheduler(&self) -> &Handle {
        &self.scheduler
    }
}

impl MonitorControl for Control {
    fn add(&self, monitor: Monitor) -> ControlFuture<'_> {
        self.scheduler.add(monitor)
    }

    fn restart(&self, id: MonitorId) -> ControlFuture<'_> {
        self.scheduler.restart(id)
    }

    fn pause(&self, id: MonitorId) -> ControlFuture<'_> {
        self.scheduler.pause(id)
    }

    fn resume(&self, id: MonitorId) -> ControlFuture<'_> {
        self.scheduler.resume(id)
    }

    /// Stops the monitor, waits for its task to end, then resolves its open alert and waits until
    /// it is stored, so no beat can fire an alert after it. With the scheduler stopped the alert
    /// is still resolved and [`SchedulerStopped`] returned.
    fn remove(&self, id: MonitorId) -> ControlFuture<'_> {
        Box::pin(async move {
            let stopped = self.scheduler.remove(id.clone()).await;
            if self.alerts.resolve(&id).await.is_err() {
                tracing::debug!(monitor = %id, "the dispatcher has stopped; alert not resolved");
            }
            stopped
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::sync::broadcast;
    use tokio_util::sync::CancellationToken;
    use valycheck_core::{Check, Health, Labels, Source, TcpCheck, Transition};
    use valycheck_notify::{
        AlertStore, Clock, Dispatcher, Notification, Notifier, RouteTree, SendError,
    };
    use valycheck_store::Store;

    use jiff::Timestamp;

    use super::*;
    use crate::scheduler::{Checks, Event, Scheduler};

    async fn next_state(events: &mut broadcast::Receiver<Event>) -> (MonitorId, Health) {
        let wait = async {
            loop {
                if let Event::State { monitor, health } = events.recv().await.unwrap() {
                    return (monitor, health);
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(10), wait).await.unwrap()
    }

    async fn paused_monitor(store: &Store) -> Monitor {
        let monitor = Monitor::new(valycheck_core::MonitorParts {
            id: MonitorId::new("ui-1"),
            name: "db".to_owned(),
            interval: "1h".parse().unwrap(),
            retries: 0,
            labels: Labels::new(),
            source: Source::Ui,
            badges: false,
            check: Check::Tcp(TcpCheck { host: "127.0.0.1".parse().unwrap(), port: 9 }),
        })
        .unwrap();
        store.insert_monitor(&monitor).await.unwrap();
        store.set_state(&monitor.id, Health::Paused).await.unwrap();
        monitor
    }

    #[tokio::test]
    async fn the_handle_controls_the_scheduler_until_it_stops() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("valycheck.db")).await.unwrap();
        let monitor = paused_monitor(&store).await;

        let shutdown = CancellationToken::new();
        let (scheduler, handle) = Scheduler::new(store.clone(), Checks, shutdown.clone());
        let mut events = handle.subscribe();
        let supervisor = tokio::spawn(scheduler.run());
        // The stored monitor starts on its own.
        assert_eq!(next_state(&mut events).await, (monitor.id.clone(), Health::Paused));

        let control: &dyn MonitorControl = &handle;
        control.restart(monitor.id.clone()).await.unwrap();
        assert_eq!(next_state(&mut events).await, (monitor.id.clone(), Health::Paused));
        control.add(monitor.clone()).await.unwrap();
        assert_eq!(next_state(&mut events).await, (monitor.id.clone(), Health::Paused));
        control.remove(monitor.id.clone()).await.unwrap();

        shutdown.cancel();
        supervisor.await.unwrap().unwrap();
        assert_eq!(control.restart(monitor.id.clone()).await, Err(SchedulerStopped));
        store.close().await;
    }

    struct Quiet;

    #[allow(clippy::unused_async_trait_impl, reason = "the trait's future, ready at once")]
    impl Notifier for Quiet {
        async fn notify(&self, _: &Notification) -> Result<(), SendError> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn removing_resolves_the_open_alert_before_it_returns() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("valycheck.db")).await.unwrap();
        let monitor = paused_monitor(&store).await;
        let shutdown = CancellationToken::new();
        let (dispatcher, alerts) = Dispatcher::new(
            RouteTree::default(),
            store.clone(),
            Quiet,
            Clock::system(),
            shutdown.clone(),
        );
        let dispatcher = tokio::spawn(dispatcher.run());
        let down = Transition { from: Health::Up, to: Health::Down, at: Timestamp::now() };
        alerts.transition(&monitor, down).await.unwrap();
        let open = async || AlertStore::open_alerts(&store).await.unwrap().len();
        let wait = async {
            while open().await == 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(10), wait).await.unwrap();

        let (scheduler, handle) = Scheduler::new(store.clone(), Checks, shutdown.clone());
        let supervisor = tokio::spawn(scheduler.run());
        // No forwarder runs here, so the resolver resolves at the dispatcher.
        let (resolver, removals) = Resolver::new(alerts, Clock::system());
        drop(removals);
        let control = Control::new(handle, resolver);
        control.remove(monitor.id.clone()).await.unwrap();
        // Stored as resolved already, so deleting the monitor loses nothing.
        assert_eq!(open().await, 0);

        shutdown.cancel();
        supervisor.await.unwrap().unwrap();
        dispatcher.await.unwrap();
        store.close().await;
    }
}
