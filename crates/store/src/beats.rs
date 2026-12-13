//! The beat and current-state repositories.

use valycheck_core::{Beat, Health, MonitorId, Outcome, Verdict};

use crate::{
    Error, Result, Store,
    codec::{
        Columns, decode_row, duration_from_db, duration_to_db, health_from_db, health_to_db,
        int_key, text_key, time_from_db, time_to_db,
    },
};

/// Stores a monitor's health. A row already holding that health is left
/// alone rather than rewritten, as it is on almost every beat: on Postgres a
/// rewrite leaves a dead tuple behind each time.
const UPSERT_STATE: &str = "INSERT INTO monitor_state (monitor_id, health, attempt) \
     VALUES ($1, $2, $3) \
     ON CONFLICT (monitor_id) DO UPDATE SET health = excluded.health, attempt = excluded.attempt \
     WHERE monitor_state.health <> excluded.health OR monitor_state.attempt <> excluded.attempt";

/// `SELECT <the columns decode reads> FROM beats ` followed by `$rest`, as
/// one string literal: the column list is written once, here, beside the
/// decoder that reads the columns by name. The rollup job reads beats with it
/// too.
macro_rules! select_beats {
    ($rest:literal) => {
        concat!(
            "SELECT id, monitor_id, at, message, latency_us, cert_expires_at, health, attempt \
             FROM beats ",
            $rest
        )
    };
}
pub(crate) use select_beats;

pub(crate) fn decode(row: &impl Columns) -> Result<Beat> {
    decode_row(
        row,
        "beats",
        |row| int_key(row, "id"),
        |row| {
            let message: Option<String> = row.col("message")?;
            let latency: Option<i64> = row.col("latency_us")?;
            let cert: Option<i64> = row.col("cert_expires_at")?;
            let health: String = row.col("health")?;
            Ok(Beat {
                monitor: MonitorId::new(row.col::<String>("monitor_id")?),
                at: time_from_db("at", row.col("at")?)?,
                outcome: Outcome {
                    verdict: message.map_or(Verdict::Up, |reason| Verdict::Down { reason }),
                    latency: latency.map(|us| duration_from_db("latency_us", us)).transpose()?,
                    cert_expires_at: cert
                        .map(|us| time_from_db("cert_expires_at", us))
                        .transpose()?,
                },
                health: health_from_db(&health, row.col("attempt")?)?,
            })
        },
    )
}

impl Store {
    /// Records `beat` and makes its health the monitor's current health,
    /// both or neither.
    ///
    /// # Errors
    ///
    /// [`Error::NoMonitor`] when the monitor does not exist,
    /// [`Error::Encode`] when a value cannot be stored, or when a query
    /// fails.
    pub async fn append_beat(&self, beat: &Beat) -> Result<()> {
        self.bounded(async {
            let message = match &beat.outcome.verdict {
                Verdict::Up => None,
                Verdict::Down { reason } => Some(reason.as_str()),
            };
            let latency = beat.outcome.latency.map(duration_to_db).transpose()?;
            let (health, attempt) = health_to_db(beat.health);
            let insert = "INSERT INTO beats (monitor_id, at, message, latency_us, cert_expires_at, \
                      health, attempt) VALUES ($1, $2, $3, $4, $5, $6, $7)";
            with_pool!(self, pool => {
                let mut tx = pool.begin().await?;
                sqlx::query(insert)
                    .bind(beat.monitor.as_str())
                    .bind(time_to_db(beat.at))
                    .bind(message)
                    .bind(latency)
                    .bind(beat.outcome.cert_expires_at.map(time_to_db))
                    .bind(health)
                    .bind(attempt)
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| Error::monitor_gone(e, &beat.monitor))?;
                sqlx::query(UPSERT_STATE)
                    .bind(beat.monitor.as_str())
                    .bind(health)
                    .bind(attempt)
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| Error::monitor_gone(e, &beat.monitor))?;
                tx.commit().await?;
            });
            Ok(())
        })
        .await
    }

    /// The monitor's latest `limit` beats, newest first.
    ///
    /// # Errors
    ///
    /// When the query fails or a stored beat no longer decodes.
    pub async fn latest_beats(&self, id: &MonitorId, limit: u32) -> Result<Vec<Beat>> {
        self.bounded(async {
            let sql = select_beats!("WHERE monitor_id = $1 ORDER BY at DESC, id DESC LIMIT $2");
            with_pool!(self, pool => {
                sqlx::query(sql)
                    .bind(id.as_str())
                    .bind(i64::from(limit))
                    .fetch_all(pool)
                    .await?
                    .iter()
                    .map(decode)
                    .collect()
            })
        })
        .await
    }

    /// Sets the monitor's current health without a beat, as pausing does.
    ///
    /// # Errors
    ///
    /// [`Error::NoMonitor`] when the monitor does not exist, or when the
    /// query fails.
    pub async fn set_state(&self, id: &MonitorId, health: Health) -> Result<()> {
        self.bounded(async {
            let (name, attempt) = health_to_db(health);
            with_pool!(self, pool => {
                sqlx::query(UPSERT_STATE)
                    .bind(id.as_str())
                    .bind(name)
                    .bind(attempt)
                    .execute(pool)
                    .await
                    .map_err(|e| Error::monitor_gone(e, id))?;
            });
            Ok(())
        })
        .await
    }

    /// The monitor's current health, or `None` before its first beat.
    ///
    /// # Errors
    ///
    /// When the query fails or the stored health no longer decodes.
    pub async fn state(&self, id: &MonitorId) -> Result<Option<Health>> {
        self.bounded(async {
            let sql = "SELECT monitor_id, health, attempt FROM monitor_state WHERE monitor_id = $1";
            with_pool!(self, pool => {
                let row = sqlx::query(sql).bind(id.as_str()).fetch_optional(pool).await?;
                Ok(row.as_ref().map(decode_state).transpose()?.map(|(_, health)| health))
            })
        })
        .await
    }

    /// Every monitor's current health, by name, in one query; a monitor
    /// before its first beat is left out.
    ///
    /// # Errors
    ///
    /// When the query fails or a stored health no longer decodes.
    pub async fn states(&self) -> Result<Vec<(MonitorId, Health)>> {
        self.bounded(async {
        let sql = "SELECT monitor_id, health, attempt FROM monitor_state";
        let mut states: Vec<(MonitorId, Health)> = with_pool!(self, pool => {
            sqlx::query(sql).fetch_all(pool).await?.iter().map(decode_state).collect::<Result<_>>()?
        });
        // Sorted here rather than by the database, whose text order depends
        // on the backend and, on Postgres, the collation.
        states.sort_unstable_by(|(a, _), (b, _)| a.as_str().cmp(b.as_str()));
        Ok(states)
        }).await
    }
}

/// A `monitor_state` row: the monitor and its health.
fn decode_state(row: &impl Columns) -> Result<(MonitorId, Health)> {
    decode_row(
        row,
        "monitor_state",
        |row| text_key(row, "monitor_id"),
        |row| {
            let health = health_from_db(&row.col::<String>("health")?, row.col("attempt")?)?;
            Ok((MonitorId::new(row.col::<String>("monitor_id")?), health))
        },
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use std::assert_matches;
    use std::time::Duration;

    use jiff::Timestamp;

    use super::*;
    use crate::monitors::tests::tcp;

    fn beat(monitor: &str, second: i64, verdict: Verdict, health: Health) -> Beat {
        Beat {
            monitor: MonitorId::new(monitor),
            at: Timestamp::from_second(1_764_000_000_i64.checked_add(second).unwrap()).unwrap(),
            outcome: Outcome {
                verdict,
                latency: Some(Duration::from_micros(12_345)),
                cert_expires_at: None,
            },
            health,
        }
    }

    fn down(reason: &str) -> Verdict {
        Verdict::Down { reason: reason.to_owned() }
    }

    store_tests! {
        async fn appended_beats_come_back_newest_first(db) {
            let store = db.fresh().await;
            store.insert_monitor(&tcp("a")).await.unwrap();
            store.insert_monitor(&tcp("b")).await.unwrap();
            let mut first = beat("a", 0, Verdict::Up, Health::Up);
            first.outcome.cert_expires_at = Some(Timestamp::from_second(1_800_000_000).unwrap());
            first.outcome.latency = None;
            let beats = [
                first,
                beat("a", 1, down("refused"), Health::Pending { attempt: 1 }),
                beat("a", 2, down("refused"), Health::Down),
            ];
            for b in &beats {
                store.append_beat(b).await.unwrap();
            }
            store.append_beat(&beat("b", 5, Verdict::Up, Health::Up)).await.unwrap();

            let id = MonitorId::new("a");
            let latest = store.latest_beats(&id, 10).await.unwrap();
            assert_eq!(latest, beats.iter().rev().cloned().collect::<Vec<_>>());
            let latest = store.latest_beats(&id, 2).await.unwrap();
            assert_eq!(latest, [beats[2].clone(), beats[1].clone()]);
            assert_eq!(store.latest_beats(&MonitorId::new("x"), 5).await.unwrap(), []);
        }

        async fn state_follows_beats_and_survives_a_restart(db) {
            let store = db.fresh().await;
            let id = MonitorId::new("a");
            {
                store.insert_monitor(&tcp("a")).await.unwrap();
                assert_eq!(store.state(&id).await.unwrap(), None);
                assert_eq!(store.states().await.unwrap(), []);
                let pending = Health::Pending { attempt: 2 };
                store.append_beat(&beat("a", 0, down("timeout"), pending)).await.unwrap();
                assert_eq!(store.state(&id).await.unwrap(), Some(pending));
                assert_eq!(store.states().await.unwrap(), [(id.clone(), pending)]);
                store.set_state(&id, Health::Paused).await.unwrap();
                store.close().await;
            }
            let store = db.reopen().await;
            assert_eq!(store.state(&id).await.unwrap(), Some(Health::Paused));
            assert_eq!(store.states().await.unwrap(), [(id, Health::Paused)]);
        }

        async fn a_state_is_stored_whether_or_not_it_changed(db) {
            let store = db.fresh().await;
            let id = MonitorId::new("a");
            store.insert_monitor(&tcp("a")).await.unwrap();
            // The same health again, a new attempt of the same health, then a
            // new health: each read back is the last one written.
            for health in [
                Health::Up,
                Health::Up,
                Health::Pending { attempt: 1 },
                Health::Pending { attempt: 2 },
                Health::Down,
                Health::Up,
            ] {
                store.set_state(&id, health).await.unwrap();
                assert_eq!(store.state(&id).await.unwrap(), Some(health));
                assert_eq!(store.states().await.unwrap(), [(id.clone(), health)]);
            }
        }

        async fn beats_and_state_need_a_monitor_and_go_with_it(db) {
            let store = db.fresh().await;
            let orphan = beat("ghost", 0, Verdict::Up, Health::Up);
            assert_matches!(
                store.append_beat(&orphan).await,
                Err(Error::NoMonitor(monitor)) if monitor == orphan.monitor
            );
            let ghost = MonitorId::new("ghost");
            assert_matches!(
                store.set_state(&ghost, Health::Up).await,
                Err(Error::NoMonitor(id)) if id == ghost
            );
            assert_eq!(store.state(&ghost).await.unwrap(), None);

            let id = MonitorId::new("a");
            store.insert_monitor(&tcp("a")).await.unwrap();
            store.append_beat(&beat("a", 0, Verdict::Up, Health::Up)).await.unwrap();
            store.upsert_file_monitor(&tcp("a")).await.unwrap();
            assert_eq!(store.latest_beats(&id, 5).await.unwrap().len(), 1);
            assert!(store.delete_monitor(&id).await.unwrap());
            assert_eq!(store.latest_beats(&id, 5).await.unwrap(), []);
            assert_eq!(store.state(&id).await.unwrap(), None);
        }
    }
}
