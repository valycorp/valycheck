//! The alert and notification-log repositories.
//!
//! The store keeps alerts as plain data: the alerting crate owns what an
//! alert means (its labels, its fingerprint) and converts to and from these.

use std::collections::{BTreeMap, HashMap};

use jiff::Timestamp;
use sqlx::QueryBuilder;
use valycheck_core::{Labels, MonitorId};

use crate::{
    Error, Result, Store,
    codec::{Columns, decode_row, int_key, json_to_db, time_from_db, time_to_db},
    error::{is_foreign_key_violation, is_unique_violation},
};

/// How many fingerprints one [`Store::latest_alerts`] query asks for, well
/// under either backend's limit on bound parameters.
const LATEST_CHUNK: usize = 500;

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

/// `SELECT <the columns decode_alert reads> FROM alerts ` followed by
/// `$rest`, as one string literal: the column list is written once, here,
/// beside the decoder that reads the columns by name.
macro_rules! select_alerts {
    ($rest:literal) => {
        concat!(
            "SELECT monitor_id, fingerprint, labels, annotations, started_at, ended_at FROM alerts ",
            $rest
        )
    };
}

/// `SELECT <the columns decode_send reads> FROM notifications ` followed by
/// `$rest`, as one string literal, as [`select_alerts!`] does for alerts.
macro_rules! select_sends {
    ($rest:literal) => {
        concat!(
            "SELECT id, receiver, group_key, at, firing, resolved, error FROM notifications ",
            $rest
        )
    };
}

/// An episode's key: its fingerprint and start, unique together.
fn alert_key(row: &impl Columns) -> Result<String> {
    Ok(format!("{} AND {}", int_key(row, "fingerprint")?, int_key(row, "started_at")?))
}

fn decode_alert(row: &impl Columns) -> Result<StoredAlert> {
    decode_row(row, "alerts", alert_key, |row| {
        let labels: String = row.col("labels")?;
        let annotations: String = row.col("annotations")?;
        let ended_at: Option<i64> = row.col("ended_at")?;
        Ok(StoredAlert {
            monitor: MonitorId::new(row.col::<String>("monitor_id")?),
            fingerprint: row.col::<i64>("fingerprint")?.cast_unsigned(),
            labels: serde_json::from_str(&labels).map_err(|e| Error::corrupt("labels", e))?,
            annotations: serde_json::from_str(&annotations)
                .map_err(|e| Error::corrupt("annotations", e))?,
            started_at: time_from_db("started_at", row.col("started_at")?)?,
            ended_at: ended_at.map(|us| time_from_db("ended_at", us)).transpose()?,
        })
    })
}

fn decode_send(row: &impl Columns) -> Result<SendRecord> {
    decode_row(
        row,
        "notifications",
        |row| int_key(row, "id"),
        |row| {
            let fingerprints = |column: &'static str| -> Result<Vec<u64>> {
                let json: String = row.col(column)?;
                let signed: Vec<i64> =
                    serde_json::from_str(&json).map_err(|e| Error::corrupt(column, e))?;
                Ok(signed.into_iter().map(i64::cast_unsigned).collect())
            };
            Ok(SendRecord {
                receiver: row.col("receiver")?,
                group_key: row.col("group_key")?,
                at: time_from_db("at", row.col("at")?)?,
                firing: fingerprints("firing")?,
                resolved: fingerprints("resolved")?,
                error: row.col("error")?,
            })
        },
    )
}

fn fingerprints_to_db(what: &'static str, fingerprints: &[u64]) -> Result<String> {
    let signed: Vec<i64> = fingerprints.iter().map(|fp| fp.cast_signed()).collect();
    json_to_db(what, &signed)
}

/// `e` as what it says about `alert`, when the database refused it: its
/// monitor is not there, or another episode of its fingerprint is open; `e`
/// itself otherwise. A unique violation can only be the partial unique index
/// `alerts_open`: the statement's `ON CONFLICT` already answers the one on
/// `(fingerprint, started_at)`, and SQLite's message names the index by its
/// column alone.
fn refused(alert: &StoredAlert, e: sqlx::Error) -> Error {
    if is_foreign_key_violation(&e) {
        Error::NoMonitor(alert.monitor.clone())
    } else if is_unique_violation(&e) {
        Error::EpisodeOpen(alert.fingerprint)
    } else {
        e.into()
    }
}

impl Store {
    /// Stores `alert`: a new episode, or the end of the stored one with the
    /// same fingerprint and start. An episode keeps its first end time.
    ///
    /// # Errors
    ///
    /// [`Error::NoMonitor`] when the monitor does not exist,
    /// [`Error::EpisodeOpen`] when another episode of the fingerprint is
    /// open, or when the query fails.
    pub async fn save_alert(&self, alert: &StoredAlert) -> Result<()> {
        let labels = json_to_db("labels", &alert.labels)?;
        let annotations = json_to_db("annotations", &alert.annotations)?;
        let sql = "INSERT INTO alerts \
                   (monitor_id, fingerprint, labels, annotations, started_at, ended_at) \
                   VALUES ($1, $2, $3, $4, $5, $6) \
                   ON CONFLICT (fingerprint, started_at) DO UPDATE SET \
                   ended_at = coalesce(alerts.ended_at, excluded.ended_at), \
                   annotations = excluded.annotations";
        with_pool!(self, pool => {
            sqlx::query(sql)
                .bind(alert.monitor.as_str())
                .bind(alert.fingerprint.cast_signed())
                .bind(&labels)
                .bind(&annotations)
                .bind(time_to_db(alert.started_at))
                .bind(alert.ended_at.map(time_to_db))
                .execute(pool)
                .await
                .map_err(|e| refused(alert, e))?;
        });
        Ok(())
    }

    /// Every alert still firing, oldest first.
    ///
    /// # Errors
    ///
    /// When the query fails or a stored alert no longer decodes.
    pub async fn open_alerts(&self) -> Result<Vec<StoredAlert>> {
        let sql = select_alerts!("WHERE ended_at IS NULL ORDER BY started_at, id");
        with_pool!(self, pool => {
            sqlx::query(sql).fetch_all(pool).await?.iter().map(decode_alert).collect()
        })
    }

    /// The latest episode of each of `fingerprints` that has one, in the
    /// order given.
    ///
    /// # Errors
    ///
    /// When a query fails or a stored alert no longer decodes.
    pub async fn latest_alerts(&self, fingerprints: &[u64]) -> Result<Vec<StoredAlert>> {
        // An episode is unique by (fingerprint, started_at), so the latest
        // start of each fingerprint names exactly one row.
        let head = select_alerts!(
            "WHERE (fingerprint, started_at) IN (SELECT fingerprint, max(started_at) \
             FROM alerts WHERE fingerprint IN ("
        );
        let mut latest = HashMap::with_capacity(fingerprints.len());
        for chunk in fingerprints.chunks(LATEST_CHUNK) {
            let alerts = with_pool!(self, pool => {
                let mut query = QueryBuilder::new(head);
                let mut list = query.separated(", ");
                for fp in chunk {
                    list.push_bind(fp.cast_signed());
                }
                query.push(") GROUP BY fingerprint)");
                query
                    .build()
                    .fetch_all(pool)
                    .await?
                    .iter()
                    .map(decode_alert)
                    .collect::<Result<Vec<_>>>()?
            });
            latest.extend(alerts.into_iter().map(|alert| (alert.fingerprint, alert)));
        }
        Ok(fingerprints.iter().filter_map(|fp| latest.get(fp).cloned()).collect())
    }

    /// Appends `send` to the notification log.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn record_send(&self, send: &SendRecord) -> Result<()> {
        let firing = fingerprints_to_db("firing", &send.firing)?;
        let resolved = fingerprints_to_db("resolved", &send.resolved)?;
        let sql = "INSERT INTO notifications (receiver, group_key, at, firing, resolved, error) \
                   VALUES ($1, $2, $3, $4, $5, $6)";
        with_pool!(self, pool => {
            sqlx::query(sql)
                .bind(&send.receiver)
                .bind(&send.group_key)
                .bind(time_to_db(send.at))
                .bind(&firing)
                .bind(&resolved)
                .bind(send.error.as_deref())
                .execute(pool)
                .await?;
        });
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
        // `firing` is always written by `fingerprints_to_db`, so an empty list
        // is exactly `[]` on either backend.
        let sql = select_sends!(
            "WHERE id IN (SELECT max(id) FROM notifications WHERE error IS NULL \
             GROUP BY receiver, group_key) AND firing <> '[]' ORDER BY id"
        );
        with_pool!(self, pool => {
            sqlx::query(sql).fetch_all(pool).await?.iter().map(decode_send).collect()
        })
    }
    /// The latest `limit` alert episodes, firing or resolved, the latest
    /// started first: the alert history.
    ///
    /// # Errors
    ///
    /// When the query fails or a stored alert no longer decodes.
    pub async fn alert_history(&self, limit: u32) -> Result<Vec<StoredAlert>> {
        let sql = select_alerts!("ORDER BY started_at DESC, id DESC LIMIT $1");
        with_pool!(self, pool => {
            sqlx::query(sql)
                .bind(i64::from(limit))
                .fetch_all(pool)
                .await?
                .iter()
                .map(decode_alert)
                .collect()
        })
    }

    /// The latest `limit` resolved alert episodes, the latest resolved
    /// first.
    ///
    /// # Errors
    ///
    /// When the query fails or a stored alert no longer decodes.
    pub async fn resolved_alerts(&self, limit: u32) -> Result<Vec<StoredAlert>> {
        let sql =
            select_alerts!("WHERE ended_at IS NOT NULL ORDER BY ended_at DESC, id DESC LIMIT $1");
        with_pool!(self, pool => {
            sqlx::query(sql)
                .bind(i64::from(limit))
                .fetch_all(pool)
                .await?
                .iter()
                .map(decode_alert)
                .collect()
        })
    }

    /// The latest `limit` send attempts to `receiver`, successful or not,
    /// the latest first: its send history.
    ///
    /// # Errors
    ///
    /// When the query fails or a stored row no longer decodes.
    pub async fn sends_to(&self, receiver: &str, limit: u32) -> Result<Vec<SendRecord>> {
        let sql = select_sends!("WHERE receiver = $1 ORDER BY id DESC LIMIT $2");
        with_pool!(self, pool => {
            sqlx::query(sql)
                .bind(receiver)
                .bind(i64::from(limit))
                .fetch_all(pool)
                .await?
                .iter()
                .map(decode_send)
                .collect()
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::assert_matches;

    use valycheck_core::{Monitor, TcpCheck};

    use super::*;
    use crate::test_support::TestDb;

    fn at(secs: i64) -> Timestamp {
        Timestamp::from_second(secs.checked_add(1_800_000_000).unwrap()).unwrap()
    }

    async fn with_monitor(db: &TestDb) -> Store {
        let store = db.fresh().await;
        let monitor = Monitor::new(valycheck_core::MonitorParts {
            id: MonitorId::new("api"),
            name: "api".into(),
            interval: "30s".parse().unwrap(),
            retries: 0,
            labels: Labels::new(),
            source: valycheck_core::Source::File,
            badges: false,
            check: valycheck_core::Check::Tcp(TcpCheck { host: "api".into(), port: 443 }),
        })
        .unwrap();
        store.insert_monitor(&monitor).await.unwrap();
        store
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

    store_tests! {
        async fn an_alert_opens_resolves_once_and_reopens_as_a_new_episode(db) {
            let store = with_monitor(db).await;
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

        async fn latest_alerts_follow_the_order_given(db) {
            let store = with_monitor(db).await;
            let (one, three) = (alert(1, 0), alert(3, 10));
            let first_two = StoredAlert { ended_at: Some(at(30)), ..alert(2, 20) };
            let two = alert(2, 40);
            for saved in [&one, &three, &first_two, &two] {
                store.save_alert(saved).await.unwrap();
            }
            let latest = store.latest_alerts(&[3, 9, 1, 2]).await.unwrap();
            assert_eq!(latest, [three, one, two]);
            assert_eq!(store.latest_alerts(&[]).await.unwrap(), []);
        }

        async fn latest_alerts_ask_for_more_fingerprints_than_one_chunk(db) {
            let store = with_monitor(db).await;
            // One episode each, the first chunk's worth and more.
            for fp in 1..=300_u64 {
                store.save_alert(&alert(fp, fp.cast_signed())).await.unwrap();
            }
            store.save_alert(&alert(777, 700)).await.unwrap();

            // One chunk's worth of fingerprints, most without an episode,
            // and `asked[250]` asking for `7` again in place of `250`; then
            // one more, which lies in the second chunk.
            let mut asked: Vec<u64> = (0..u64::try_from(LATEST_CHUNK).unwrap()).collect();
            asked[250] = 7;
            asked.push(777);
            assert_eq!(asked.len(), LATEST_CHUNK + 1);

            let latest = store.latest_alerts(&asked).await.unwrap();
            let expected: Vec<StoredAlert> = asked
                .iter()
                .filter(|&&fp| (1..=300).contains(&fp) || fp == 777)
                .map(|&fp| alert(fp, if fp == 777 { 700 } else { fp.cast_signed() }))
                .collect();
            // The episodes of `1..=300` but `250`, `7` once more, and `777`.
            assert_eq!(latest.len(), 301);
            assert_eq!(latest, expected, "in the order asked");
        }

        async fn two_open_episodes_of_one_fingerprint_are_refused(db) {
            let store = with_monitor(db).await;
            store.save_alert(&alert(1, 0)).await.unwrap();
            assert_matches!(store.save_alert(&alert(1, 30)).await, Err(Error::EpisodeOpen(1)));
        }

        async fn an_alert_needs_its_monitor(db) {
            let store = with_monitor(db).await;
            let orphan = StoredAlert { monitor: MonitorId::new("ghost"), ..alert(1, 0) };
            assert_matches!(
                store.save_alert(&orphan).await,
                Err(Error::NoMonitor(monitor)) if monitor == orphan.monitor
            );
            assert_eq!(store.open_alerts().await.unwrap(), []);
        }

        async fn last_sends_are_the_latest_successes_still_firing(db) {
            let store = db.fresh().await;
            let sent = send("a", 0, &[1, u64::MAX], None);
            store.record_send(&sent).await.unwrap();
            store.record_send(&send("a", 10, &[1, 2], Some("timeout"))).await.unwrap();
            store.record_send(&send("b", 20, &[3], None)).await.unwrap();
            store.record_send(&send("b", 30, &[], None)).await.unwrap();
            assert_eq!(store.last_sends().await.unwrap(), [sent]);
        }

        async fn history_lists_episodes_newest_first_and_resolved_by_end(db) {
            let store = with_monitor(db).await;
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

        async fn sends_to_is_one_receivers_log_newest_first(db) {
            let store = db.fresh().await;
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
}
