//! What the dispatcher stores, and the [`Store`] that stores it.

use std::collections::BTreeSet;

use valycheck_core::MonitorId;
use valycheck_store::{SendRecord, Store, StoredAlert};

use crate::{Alert, Fingerprint, GroupKey, SendLog};

/// What the dispatcher stores: alerts and the notification log.
///
/// The dispatcher never retries a failed store call and never stops on one:
/// it logs the error and carries on with what it holds in memory, as each
/// method's `# Errors` section says.
pub trait AlertStore: Send + Sync + 'static {
    /// Stores `alert` of `monitor`, a new one or the end of a stored one.
    ///
    /// # Errors
    ///
    /// The store's error when the write fails. The dispatcher logs it and
    /// keeps the alert's new state in memory only, grouped and notified as
    /// usual; it is not retried, so a restart loses that state.
    fn save_alert(
        &self,
        monitor: &MonitorId,
        alert: &Alert,
    ) -> impl Future<Output = valycheck_store::Result<()>> + Send;
    /// Every alert still firing.
    ///
    /// # Errors
    ///
    /// The store's error when the read fails. The dispatcher reads this once
    /// at start; on an error it logs it and starts with no open alerts: the
    /// alerts the store holds as firing are not grouped or notified by this
    /// run of the dispatcher.
    fn open_alerts(
        &self,
    ) -> impl Future<Output = valycheck_store::Result<Vec<(MonitorId, Alert)>>> + Send;
    /// The latest alert of each of `fingerprints` that has one.
    ///
    /// # Errors
    ///
    /// The store's error when the read fails. The dispatcher reads this once
    /// at start, for alerts resolved since a receiver was last told they
    /// fired; on an error it logs it and those receivers are not told of the
    /// resolution.
    fn latest_alerts(
        &self,
        fingerprints: &[Fingerprint],
    ) -> impl Future<Output = valycheck_store::Result<Vec<(MonitorId, Alert)>>> + Send;
    /// Appends `send` to the notification log.
    ///
    /// # Errors
    ///
    /// The store's error when the write fails. The dispatcher logs it and
    /// still keeps a successful send in memory, so the group is not notified
    /// again before its next interval, but a restart does not see the send.
    /// It is not retried.
    fn record_send(
        &self,
        send: &SendLog,
    ) -> impl Future<Output = valycheck_store::Result<()>> + Send;
    /// The latest successful send of each receiver and group that still
    /// reported something firing.
    ///
    /// # Errors
    ///
    /// The store's error when the read fails. The dispatcher reads this once
    /// at start; on an error it logs it and starts with an empty log, so
    /// every group with firing alerts is notified again.
    fn last_sends(&self) -> impl Future<Output = valycheck_store::Result<Vec<SendLog>>> + Send;
}

fn alert_to_store(monitor: &MonitorId, alert: &Alert) -> StoredAlert {
    StoredAlert {
        monitor: monitor.clone(),
        fingerprint: alert.fingerprint().get(),
        labels: alert.labels().clone(),
        annotations: alert.annotations().clone(),
        started_at: alert.started_at(),
        ended_at: alert.ended_at(),
    }
}

fn alert_from_store(stored: StoredAlert) -> (MonitorId, Alert) {
    let alert =
        Alert::restore(stored.labels, stored.annotations, stored.started_at, stored.ended_at);
    (stored.monitor, alert)
}

fn send_from_store(record: SendRecord) -> SendLog {
    let fingerprints = |fps: Vec<u64>| fps.into_iter().map(Fingerprint::from_stored).collect();
    SendLog {
        receiver: record.receiver,
        group_key: GroupKey::from_stored(record.group_key),
        at: record.at,
        firing: fingerprints(record.firing),
        resolved: fingerprints(record.resolved),
        error: record.error,
    }
}

impl AlertStore for Store {
    async fn save_alert(&self, monitor: &MonitorId, alert: &Alert) -> valycheck_store::Result<()> {
        Self::save_alert(self, &alert_to_store(monitor, alert)).await
    }

    async fn open_alerts(&self) -> valycheck_store::Result<Vec<(MonitorId, Alert)>> {
        Ok(Self::open_alerts(self).await?.into_iter().map(alert_from_store).collect())
    }

    async fn latest_alerts(
        &self,
        fingerprints: &[Fingerprint],
    ) -> valycheck_store::Result<Vec<(MonitorId, Alert)>> {
        let raw: Vec<u64> = fingerprints.iter().map(|fp| fp.get()).collect();
        Ok(Self::latest_alerts(self, &raw).await?.into_iter().map(alert_from_store).collect())
    }

    async fn record_send(&self, send: &SendLog) -> valycheck_store::Result<()> {
        let fingerprints = |fps: &BTreeSet<Fingerprint>| fps.iter().map(|fp| fp.get()).collect();
        let record = SendRecord {
            receiver: send.receiver.clone(),
            group_key: send.group_key.as_str().to_owned(),
            at: send.at,
            firing: fingerprints(&send.firing),
            resolved: fingerprints(&send.resolved),
            error: send.error.clone(),
        };
        Self::record_send(self, &record).await
    }

    async fn last_sends(&self) -> valycheck_store::Result<Vec<SendLog>> {
        Ok(Self::last_sends(self).await?.into_iter().map(send_from_store).collect())
    }
}
