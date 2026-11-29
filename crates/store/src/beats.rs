//! The beat and current-state repositories.

use sqlx::{Row, Sqlite, sqlite::SqliteRow};
use valycheck_core::{Beat, Health, MonitorId, Outcome, Verdict};

use crate::{
    Result, Store,
    codec::{
        duration_from_db, duration_to_db, health_from_db, health_to_db, time_from_db, time_to_db,
    },
};

const UPSERT_STATE: &str = "INSERT INTO monitor_state (monitor_id, health, attempt) VALUES (?, ?, ?) \
     ON CONFLICT (monitor_id) DO UPDATE SET health = excluded.health, attempt = excluded.attempt";

pub(crate) fn decode(row: &SqliteRow) -> Result<Beat> {
    let message: Option<String> = row.try_get("message")?;
    let latency: Option<i64> = row.try_get("latency_us")?;
    let cert: Option<i64> = row.try_get("cert_expires_at")?;
    let health: String = row.try_get("health")?;
    Ok(Beat {
        monitor: MonitorId::new(row.try_get::<String, _>("monitor_id")?),
        at: time_from_db("at", row.try_get("at")?)?,
        outcome: Outcome {
            verdict: message.map_or(Verdict::Up, |reason| Verdict::Down { reason }),
            latency: latency.map(|us| duration_from_db("latency_us", us)).transpose()?,
            cert_expires_at: cert.map(|us| time_from_db("cert_expires_at", us)).transpose()?,
        },
        health: health_from_db(&health, row.try_get("attempt")?)?,
    })
}

fn upsert_state(
    id: &MonitorId,
    health: Health,
) -> sqlx::query::Query<'_, Sqlite, sqlx::sqlite::SqliteArguments> {
    let (name, attempt) = health_to_db(health);
    sqlx::query(UPSERT_STATE).bind(id.as_str()).bind(name).bind(attempt)
}

impl Store {
    /// Records `beat` and makes its health the monitor's current health,
    /// both or neither.
    ///
    /// # Errors
    ///
    /// When the monitor does not exist, a value cannot be stored, or the
    /// query fails.
    pub async fn append_beat(&self, beat: &Beat) -> Result<()> {
        let message = match &beat.outcome.verdict {
            Verdict::Up => None,
            Verdict::Down { reason } => Some(reason.as_str()),
        };
        let latency = beat.outcome.latency.map(duration_to_db).transpose()?;
        let (health, attempt) = health_to_db(beat.health);
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO beats (monitor_id, at, message, latency_us, cert_expires_at, health, \
             attempt) VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(beat.monitor.as_str())
        .bind(time_to_db(beat.at))
        .bind(message)
        .bind(latency)
        .bind(beat.outcome.cert_expires_at.map(time_to_db))
        .bind(health)
        .bind(attempt)
        .execute(&mut *tx)
        .await?;
        upsert_state(&beat.monitor, beat.health).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    /// The monitor's latest `limit` beats, newest first.
    ///
    /// # Errors
    ///
    /// When the query fails or a stored beat no longer decodes.
    pub async fn latest_beats(&self, id: &MonitorId, limit: u32) -> Result<Vec<Beat>> {
        sqlx::query(
            "SELECT monitor_id, at, message, latency_us, cert_expires_at, health, attempt \
             FROM beats WHERE monitor_id = ? ORDER BY at DESC, id DESC LIMIT ?",
        )
        .bind(id.as_str())
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await?
        .iter()
        .map(decode)
        .collect()
    }

    /// Sets the monitor's current health without a beat, as pausing does.
    ///
    /// # Errors
    ///
    /// When the monitor does not exist or the query fails.
    pub async fn set_state(&self, id: &MonitorId, health: Health) -> Result<()> {
        upsert_state(id, health).execute(&self.pool).await?;
        Ok(())
    }

    /// The monitor's current health, or `None` before its first beat.
    ///
    /// # Errors
    ///
    /// When the query fails or the stored health no longer decodes.
    pub async fn state(&self, id: &MonitorId) -> Result<Option<Health>> {
        let row = sqlx::query("SELECT health, attempt FROM monitor_state WHERE monitor_id = ?")
            .bind(id.as_str())
            .fetch_optional(&self.pool)
            .await?;
        row.map(|row| health_from_db(&row.try_get::<String, _>(0)?, row.try_get(1)?)).transpose()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use jiff::Timestamp;

    use super::*;
    use crate::{Error, monitors::tests::tcp, test_support::fresh};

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

    #[tokio::test]
    async fn appended_beats_come_back_newest_first() {
        let (store, _dir) = fresh().await;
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

    #[tokio::test]
    async fn state_follows_beats_and_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("valycheck.db");
        let id = MonitorId::new("a");
        {
            let store = Store::open(&path).await.unwrap();
            store.insert_monitor(&tcp("a")).await.unwrap();
            assert_eq!(store.state(&id).await.unwrap(), None);
            let pending = Health::Pending { attempt: 2 };
            store.append_beat(&beat("a", 0, down("timeout"), pending)).await.unwrap();
            assert_eq!(store.state(&id).await.unwrap(), Some(pending));
            store.set_state(&id, Health::Paused).await.unwrap();
            store.close().await;
        }
        let store = Store::open(&path).await.unwrap();
        assert_eq!(store.state(&id).await.unwrap(), Some(Health::Paused));
    }

    #[tokio::test]
    async fn beats_and_state_need_a_monitor_and_go_with_it() {
        let (store, _dir) = fresh().await;
        let orphan = beat("ghost", 0, Verdict::Up, Health::Up);
        assert!(matches!(store.append_beat(&orphan).await, Err(Error::Db(_))));
        let ghost = MonitorId::new("ghost");
        assert!(store.set_state(&ghost, Health::Up).await.is_err());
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
