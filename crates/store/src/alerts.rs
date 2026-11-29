//! The alert and notification-log repositories.
//!
//! The store keeps alerts as plain data: the alerting crate owns what an
//! alert means (its labels, its fingerprint) and converts to and from these.

use std::collections::BTreeMap;

use jiff::Timestamp;
use sqlx::{Row, sqlite::SqliteRow};
use valycheck_core::{Labels, MonitorId};

use crate::{
    Error, Result, Store,
    codec::{time_from_db, time_to_db},
};

/// One alert episode: a monitor down from `started_at` until `ended_at`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredAlert {
    /// The monitor the alert is about.
    pub monitor: MonitorId,
    /// The hash of `labels`, as the alerting crate computes it.
    pub fingerprint: u64,
    /// The alert's labels.
    pub labels: Labels,
    /// Free-form text about the alert.
    pub annotations: BTreeMap<String, String>,
    /// When the monitor went down.
    pub started_at: Timestamp,
    /// When it came back; `None` while firing.
    pub ended_at: Option<Timestamp>,
}

/// One notification attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendRecord {
    /// The receiver it went to.
    pub receiver: String,
    /// The alert group it was about.
    pub group_key: String,
    /// When it was attempted.
    pub at: Timestamp,
    /// The fingerprints reported firing.
    pub firing: Vec<u64>,
    /// The fingerprints reported resolved.
    pub resolved: Vec<u64>,
    /// Why it failed; `None` when it was sent.
    pub error: Option<String>,
}

fn decode_alert(row: &SqliteRow) -> Result<StoredAlert> {
    let labels: String = row.try_get("labels")?;
    let annotations: String = row.try_get("annotations")?;
    let ended_at: Option<i64> = row.try_get("ended_at")?;
    Ok(StoredAlert {
        monitor: MonitorId::new(row.try_get::<String, _>("monitor_id")?),
        fingerprint: row.try_get::<i64, _>("fingerprint")?.cast_unsigned(),
        labels: serde_json::from_str(&labels).map_err(|e| Error::corrupt("labels", e))?,
        annotations: serde_json::from_str(&annotations)
            .map_err(|e| Error::corrupt("annotations", e))?,
        started_at: time_from_db("started_at", row.try_get("started_at")?)?,
        ended_at: ended_at.map(|us| time_from_db("ended_at", us)).transpose()?,
    })
}

fn decode_send(row: &SqliteRow) -> Result<SendRecord> {
    let fingerprints = |column: &'static str| -> Result<Vec<u64>> {
        let json: String = row.try_get(column)?;
        let signed: Vec<i64> =
            serde_json::from_str(&json).map_err(|e| Error::corrupt(column, e))?;
        Ok(signed.into_iter().map(i64::cast_unsigned).collect())
    };
    Ok(SendRecord {
        receiver: row.try_get("receiver")?,
        group_key: row.try_get("group_key")?,
        at: time_from_db("at", row.try_get("at")?)?,
        firing: fingerprints("firing")?,
        resolved: fingerprints("resolved")?,
        error: row.try_get("error")?,
    })
}

fn fingerprints_to_db(what: &'static str, fingerprints: &[u64]) -> Result<String> {
    let signed: Vec<i64> = fingerprints.iter().map(|fp| fp.cast_signed()).collect();
    serde_json::to_string(&signed).map_err(|e| Error::encode(what, e))
}

impl Store {
    /// Stores `alert`: a new episode, or the end of the stored one with the
    /// same fingerprint and start. An episode keeps its first end time.
    ///
    /// # Errors
    ///
    /// When the monitor does not exist, another episode of the fingerprint
    /// is open, or the query fails.
    pub async fn save_alert(&self, alert: &StoredAlert) -> Result<()> {
        let json = |what, value: Result<String, serde_json::Error>| {
            value.map_err(|e| Error::encode(what, e))
        };
        sqlx::query("INSERT INTO alerts (monitor_id, fingerprint, labels, annotations, started_at, ended_at) VALUES (?, ?, ?, ?, ?, ?) \
             ON CONFLICT (fingerprint, started_at) DO UPDATE SET \
             ended_at = coalesce(alerts.ended_at, excluded.ended_at), \
             annotations = excluded.annotations")
        .bind(alert.monitor.as_str())
        .bind(alert.fingerprint.cast_signed())
        .bind(json("labels", serde_json::to_string(&alert.labels))?)
        .bind(json("annotations", serde_json::to_string(&alert.annotations))?)
        .bind(time_to_db(alert.started_at))
        .bind(alert.ended_at.map(time_to_db))
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Every alert still firing, oldest first.
    ///
    /// # Errors
    ///
    /// When the query fails or a stored alert no longer decodes.
    pub async fn open_alerts(&self) -> Result<Vec<StoredAlert>> {
        sqlx::query("SELECT monitor_id, fingerprint, labels, annotations, started_at, ended_at FROM alerts WHERE ended_at IS NULL ORDER BY started_at, id")
        .fetch_all(&self.pool)
        .await?
        .iter()
        .map(decode_alert)
        .collect()
    }

    /// The latest episode of each of `fingerprints` that has one, in the
    /// order given.
    ///
    /// # Errors
    ///
    /// When a query fails or a stored alert no longer decodes.
    pub async fn latest_alerts(&self, fingerprints: &[u64]) -> Result<Vec<StoredAlert>> {
        let mut out = Vec::with_capacity(fingerprints.len());
        for fp in fingerprints {
            let row = sqlx::query(
                "SELECT monitor_id, fingerprint, labels, annotations, started_at, ended_at FROM alerts \
                 WHERE fingerprint = ? ORDER BY started_at DESC, id DESC LIMIT 1",
            ).bind(fp.cast_signed()).fetch_optional(&self.pool).await?;
            if let Some(row) = row {
                out.push(decode_alert(&row)?);
            }
        }
        Ok(out)
    }

    /// Appends `send` to the notification log.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn record_send(&self, send: &SendRecord) -> Result<()> {
        sqlx::query("INSERT INTO notifications (receiver, group_key, at, firing, resolved, error) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(&send.receiver)
        .bind(&send.group_key)
        .bind(time_to_db(send.at))
        .bind(fingerprints_to_db("firing", &send.firing)?)
        .bind(fingerprints_to_db("resolved", &send.resolved)?)
        .bind(send.error.as_deref())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// The latest successful send of each receiver and group, where that
    /// send still reported something firing: what a restarted dispatcher
    /// compares its next notifications with. A group whose last send
    /// reported nothing firing is as good as never notified, so it is left
    /// out.
    ///
    /// # Errors
    ///
    /// When the query fails or a stored row no longer decodes.
    pub async fn last_sends(&self) -> Result<Vec<SendRecord>> {
        sqlx::query("SELECT receiver, group_key, at, firing, resolved, error FROM notifications WHERE id IN \
             (SELECT max(id) FROM notifications WHERE error IS NULL GROUP BY receiver, group_key) \
             AND json_array_length(firing) > 0 ORDER BY id")
        .fetch_all(&self.pool)
        .await?
        .iter()
        .map(decode_send)
        .collect()
    }
    /// The latest `limit` alert episodes, firing or resolved, the latest
    /// started first: the alert history.
    ///
    /// # Errors
    ///
    /// When the query fails or a stored alert no longer decodes.
    pub async fn alert_history(&self, limit: u32) -> Result<Vec<StoredAlert>> {
        sqlx::query(
            "SELECT monitor_id, fingerprint, labels, annotations, started_at, ended_at FROM alerts \
             ORDER BY started_at DESC, id DESC LIMIT ?",
        )
        .bind(limit)
        .fetch_all(&self.pool)
        .await?
        .iter()
        .map(decode_alert)
        .collect()
    }

    /// The latest `limit` resolved alert episodes, the latest resolved
    /// first.
    ///
    /// # Errors
    ///
    /// When the query fails or a stored alert no longer decodes.
    pub async fn resolved_alerts(&self, limit: u32) -> Result<Vec<StoredAlert>> {
        sqlx::query(
            "SELECT monitor_id, fingerprint, labels, annotations, started_at, ended_at FROM alerts \
             WHERE ended_at IS NOT NULL ORDER BY ended_at DESC, id DESC LIMIT ?",
        )
        .bind(limit)
        .fetch_all(&self.pool)
        .await?
        .iter()
        .map(decode_alert)
        .collect()
    }

    /// The latest `limit` send attempts to `receiver`, successful or not,
    /// the latest first: its send history.
    ///
    /// # Errors
    ///
    /// When the query fails or a stored row no longer decodes.
    pub async fn sends_to(&self, receiver: &str, limit: u32) -> Result<Vec<SendRecord>> {
        sqlx::query(
            "SELECT receiver, group_key, at, firing, resolved, error FROM notifications \
             WHERE receiver = ? ORDER BY id DESC LIMIT ?",
        )
        .bind(receiver)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?
        .iter()
        .map(decode_send)
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use valycheck_core::{Monitor, TcpCheck};

    use super::*;
    use crate::test_support::fresh;

    fn at(secs: i64) -> Timestamp {
        Timestamp::from_second(secs.checked_add(1_800_000_000).unwrap()).unwrap()
    }

    async fn with_monitor() -> (Store, tempfile::TempDir) {
        let (store, dir) = fresh().await;
        let monitor = Monitor {
            id: MonitorId::new("api"),
            name: "api".into(),
            interval: "30s".parse().unwrap(),
            retries: 0,
            labels: Labels::new(),
            source: valycheck_core::Source::File,
            badges: false,
            check: valycheck_core::Check::Tcp(TcpCheck { host: "api".into(), port: 443 }),
        };
        store.insert_monitor(&monitor).await.unwrap();
        (store, dir)
    }

    fn alert(fingerprint: u64, started: i64) -> StoredAlert {
        StoredAlert {
            monitor: MonitorId::new("api"),
            fingerprint,
            labels: Labels::from([("monitor".to_owned(), "api".to_owned())]),
            annotations: BTreeMap::from([("summary".to_owned(), "api is down".to_owned())]),
            started_at: at(started),
            ended_at: None,
        }
    }

    #[tokio::test]
    async fn an_alert_opens_resolves_once_and_reopens_as_a_new_episode() {
        let (store, _dir) = with_monitor().await;
        // Above i64::MAX, to check the two's-complement round trip.
        let fp = u64::MAX - 7;
        let first = alert(fp, 0);
        store.save_alert(&first).await.unwrap();
        store.save_alert(&first).await.unwrap();
        assert_eq!(store.open_alerts().await.unwrap(), std::slice::from_ref(&first));

        let resolved = StoredAlert { ended_at: Some(at(60)), ..first.clone() };
        store.save_alert(&resolved).await.unwrap();
        store.save_alert(&StoredAlert { ended_at: Some(at(90)), ..first }).await.unwrap();
        assert_eq!(store.open_alerts().await.unwrap(), []);
        assert_eq!(store.latest_alerts(&[fp, 1]).await.unwrap(), [resolved]);

        let second = alert(fp, 120);
        store.save_alert(&second).await.unwrap();
        assert_eq!(store.open_alerts().await.unwrap(), std::slice::from_ref(&second));
        assert_eq!(store.latest_alerts(&[fp]).await.unwrap(), [second]);
    }

    #[tokio::test]
    async fn two_open_episodes_of_one_fingerprint_are_refused() {
        let (store, _dir) = with_monitor().await;
        store.save_alert(&alert(1, 0)).await.unwrap();
        assert!(store.save_alert(&alert(1, 30)).await.is_err());
    }

    fn send(group: &str, at_secs: i64, firing: &[u64], error: Option<&str>) -> SendRecord {
        SendRecord {
            receiver: "pager".into(),
            group_key: group.into(),
            at: at(at_secs),
            firing: firing.to_vec(),
            resolved: vec![u64::MAX],
            error: error.map(str::to_owned),
        }
    }

    #[tokio::test]
    async fn last_sends_are_the_latest_successes_still_firing() {
        let (store, _dir) = fresh().await;
        let sent = send("a", 0, &[1, u64::MAX], None);
        store.record_send(&sent).await.unwrap();
        store.record_send(&send("a", 10, &[1, 2], Some("timeout"))).await.unwrap();
        store.record_send(&send("b", 20, &[3], None)).await.unwrap();
        store.record_send(&send("b", 30, &[], None)).await.unwrap();
        assert_eq!(store.last_sends().await.unwrap(), [sent]);
    }
    #[tokio::test]
    async fn history_lists_episodes_newest_first_and_resolved_by_end() {
        let (store, _dir) = with_monitor().await;
        let old = StoredAlert { ended_at: Some(at(100)), ..alert(1, 0) };
        let later = StoredAlert { ended_at: Some(at(50)), ..alert(2, 10) };
        let open = alert(3, 200);
        for a in [&old, &later, &open] {
            store.save_alert(a).await.unwrap();
        }
        assert_eq!(
            store.alert_history(10).await.unwrap(),
            [open.clone(), later.clone(), old.clone()]
        );
        assert_eq!(store.alert_history(1).await.unwrap(), [open]);
        assert_eq!(store.resolved_alerts(10).await.unwrap(), [old, later]);
    }

    #[tokio::test]
    async fn sends_to_is_one_receivers_log_newest_first() {
        let (store, _dir) = fresh().await;
        let first = send("a", 0, &[1], None);
        let failed = send("a", 10, &[1], Some("timeout"));
        store.record_send(&first).await.unwrap();
        store.record_send(&failed).await.unwrap();
        store.record_send(&SendRecord { receiver: "mail".into(), ..first.clone() }).await.unwrap();
        assert_eq!(store.sends_to("pager", 10).await.unwrap(), [failed.clone(), first]);
        assert_eq!(store.sends_to("pager", 1).await.unwrap(), [failed]);
        assert_eq!(store.sends_to("nobody", 10).await.unwrap(), []);
    }
}
