//! A fake [`AlertStore`] for the receivers' tests that run a real
//! [`Dispatcher`](super::Dispatcher).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::Notify;
use valycheck_core::MonitorId;

use super::AlertStore;
use crate::{Alert, Fingerprint, SendLog};

/// How long [`SendHistory::first`] waits for a send.
const WAIT: Duration = Duration::from_secs(10);

/// An [`AlertStore`] that keeps only the send log, and signals each send.
#[derive(Debug, Default)]
pub(crate) struct SendHistory {
    sends: Mutex<Vec<SendLog>>,
    recorded: Notify,
}

impl SendHistory {
    /// The first send logged, once there is one.
    ///
    /// # Panics
    ///
    /// When nothing is logged within ten seconds.
    pub(crate) async fn first(&self) -> SendLog {
        let first = async {
            loop {
                let first = self.sends.lock().unwrap().first().cloned();
                if let Some(send) = first {
                    return send;
                }
                self.recorded.notified().await;
            }
        };
        tokio::time::timeout(WAIT, first).await.expect("no send was logged")
    }

    /// Every send logged so far.
    pub(crate) fn sends(&self) -> Vec<SendLog> {
        self.sends.lock().unwrap().clone()
    }
}

#[allow(clippy::unused_async_trait_impl, reason = "the trait's futures, ready at once")]
impl AlertStore for Arc<SendHistory> {
    async fn save_alert(&self, _: &MonitorId, _: &Alert) -> valycheck_store::Result<()> {
        Ok(())
    }

    async fn open_alerts(&self) -> valycheck_store::Result<Vec<(MonitorId, Alert)>> {
        Ok(Vec::new())
    }

    async fn latest_alerts(
        &self,
        _: &[Fingerprint],
    ) -> valycheck_store::Result<Vec<(MonitorId, Alert)>> {
        Ok(Vec::new())
    }

    async fn record_send(&self, send: &SendLog) -> valycheck_store::Result<()> {
        self.sends.lock().unwrap().push(send.clone());
        // A permit is stored when nobody waits yet, so no send is missed.
        self.recorded.notify_one();
        Ok(())
    }

    async fn last_sends(&self) -> valycheck_store::Result<Vec<SendLog>> {
        Ok(Vec::new())
    }
}
