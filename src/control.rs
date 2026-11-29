//! The web UI's [`MonitorControl`] over the scheduler's command channel.

use valycheck_core::{Monitor, MonitorId};
use valycheck_web::{ControlFuture, MonitorControl, SchedulerStopped};

use crate::scheduler::{Command, Handle};

impl Handle {
    fn control(&self, command: Command) -> ControlFuture<'_> {
        Box::pin(async move { self.send(command).await.map_err(|_| SchedulerStopped) })
    }
}

impl MonitorControl for Handle {
    fn add(&self, monitor: Monitor) -> ControlFuture<'_> {
        self.control(Command::Add(monitor))
    }

    fn restart(&self, id: MonitorId) -> ControlFuture<'_> {
        self.control(Command::Restart(id))
    }

    fn remove(&self, id: MonitorId) -> ControlFuture<'_> {
        self.control(Command::Remove(id))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::sync::broadcast;
    use tokio_util::sync::CancellationToken;
    use valycheck_core::{Check, Health, Labels, Source, TcpCheck};
    use valycheck_store::Store;

    use super::*;
    use crate::scheduler::{Checks, Event, Scheduler};

    /// The next `State` event, within an upper bound.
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

    #[tokio::test]
    async fn the_handle_controls_the_scheduler_until_it_stops() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("valycheck.db")).await.unwrap();
        let monitor = Monitor {
            id: MonitorId::new("ui-1"),
            name: "db".to_owned(),
            interval: "1h".parse().unwrap(),
            retries: 0,
            labels: Labels::new(),
            source: Source::Ui,
            check: Check::Tcp(TcpCheck { host: "127.0.0.1".to_owned(), port: 9 }),
        };
        store.insert_monitor(&monitor).await.unwrap();
        // Paused, so the task runs no check and needs no network.
        store.set_state(&monitor.id, Health::Paused).await.unwrap();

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
        supervisor.await.unwrap();
        assert_eq!(control.restart(monitor.id.clone()).await, Err(SchedulerStopped));
        store.close().await;
    }
}
