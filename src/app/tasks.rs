//! The running binary's background tasks, supervised together: a task that
//! ends before shutdown is a failure [`super::run`] stops on, and at
//! shutdown every task is joined, whatever another one ended with.

use std::{collections::HashMap, time::Duration};

use tokio::task::{Id, JoinError, JoinSet};

/// How long the tasks get to stop after shutdown before they are aborted.
/// Under Docker's default 10 s stop timeout, and well under Kubernetes'
/// 30 s grace period, so the store is closed before the SIGKILL that
/// follows either.
pub const DRAIN_DEADLINE: Duration = Duration::from_secs(8);

/// What a task ended with: `Err` with why it failed.
pub type Outcome = Result<(), String>;

/// The background tasks, each with a name for the logs.
#[derive(Debug, Default)]
pub struct Tasks {
    set: JoinSet<Outcome>,
    names: HashMap<Id, &'static str>,
}

impl Tasks {
    /// Starts `task` as `name`.
    pub fn spawn(
        &mut self,
        name: &'static str,
        task: impl Future<Output = Outcome> + Send + 'static,
    ) {
        let id = self.set.spawn(task).id();
        self.names.insert(id, name);
    }

    /// Starts `task`, which cannot fail other than by panicking, as `name`.
    pub fn spawn_job(
        &mut self,
        name: &'static str,
        task: impl Future<Output = ()> + Send + 'static,
    ) {
        self.spawn(name, async move {
            task.await;
            Ok(())
        });
    }

    /// Waits for the first task to end, which before shutdown none should,
    /// and says how it did. Never resolves when there are no tasks.
    pub async fn first_ended(&mut self) -> String {
        let Some((name, joined)) = self.join_next().await else {
            return std::future::pending().await;
        };
        outcome(name, joined).err().unwrap_or_else(|| format!("{name} stopped before shutdown"))
    }

    /// Joins every task, logging each one that failed, and returns the
    /// first failure: one failing does not stop the others being joined.
    pub async fn drain(&mut self) -> Outcome {
        let mut first = Ok(());
        while let Some((name, joined)) = self.join_next().await {
            let ended = outcome(name, joined);
            if let Err(e) = &ended {
                tracing::error!(task = name, error = %e, "task failed");
            }
            first = first.and(ended);
        }
        first
    }

    /// Aborts every task still running and waits for them to end.
    pub async fn abort(&mut self) {
        self.set.shutdown().await;
        self.names.clear();
    }

    /// The next task to end, by name, with what it ended with.
    async fn join_next(&mut self) -> Option<(&'static str, Result<Outcome, JoinError>)> {
        let joined = self.set.join_next_with_id().await?;
        let id = match &joined {
            Ok((id, _)) => *id,
            Err(e) => e.id(),
        };
        let name = self.names.remove(&id).unwrap_or("a background task");
        Some((name, joined.map(|(_, ended)| ended)))
    }
}

/// What task `name` ended with, a panic and a cancellation told apart.
fn outcome(name: &str, joined: Result<Outcome, JoinError>) -> Outcome {
    match joined {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(format!("{name} failed: {e}")),
        Err(e) if e.is_panic() => Err(format!("{name} panicked: {e}")),
        Err(e) if e.is_cancelled() => Err(format!("{name} was cancelled")),
        Err(e) => Err(format!("{name} failed: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        future::pending,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
    };

    use super::*;

    #[tokio::test]
    async fn a_task_ending_before_shutdown_is_reported_by_name() {
        let mut tasks = Tasks::default();
        tasks.spawn_job("scheduler", pending());
        tasks.spawn_job("alert forwarder", async {});
        assert_eq!(tasks.first_ended().await, "alert forwarder stopped before shutdown");

        tasks.spawn("web server", async { Err("address in use".to_owned()) });
        assert_eq!(tasks.first_ended().await, "web server failed: address in use");
        tasks.abort().await;
        assert!(tasks.set.is_empty());
    }

    #[tokio::test]
    async fn the_drain_joins_every_task_past_a_panic() {
        let mut tasks = Tasks::default();
        let finished = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&finished);
        tasks.spawn_job("upkeep", async {
            panic!("boom");
        });
        tasks.spawn_job("scheduler", async move {
            tokio::task::yield_now().await;
            flag.store(true, Ordering::SeqCst);
        });

        let err = tasks.drain().await.unwrap_err();
        assert!(err.starts_with("upkeep panicked"), "{err}");
        assert!(finished.load(Ordering::SeqCst));
        assert!(tasks.set.is_empty() && tasks.names.is_empty());
    }

    #[tokio::test]
    async fn a_cancelled_task_is_not_reported_as_a_panic() {
        let task = tokio::spawn(pending::<Outcome>());
        task.abort();
        assert_eq!(outcome("reloader", task.await), Err("reloader was cancelled".to_owned()));
    }
}
