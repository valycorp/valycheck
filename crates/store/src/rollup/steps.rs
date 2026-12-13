//! The rollup and retention steps on each backend, which the jobs of
//! [`crate::Store`] call.

use super::{
    Buckets, CHUNK_BUCKETS, Duration, KEEP_HOURLY_US, KEEP_MINUTELY_US, Level, PruneReport, Result,
    Rollup, decode_beat, decode_source, floor, json_to_db, micros, time_to_db,
};

/// What the `prune` step deletes from each table: the rows before `$1`, at
/// most `$2` of them. Each statement filters on the time alone, so each
/// table has an index that starts with it.
pub(super) const DELETES: [&str; 3] = [
    "DELETE FROM beats WHERE id IN (SELECT id FROM beats WHERE at < $1 LIMIT $2)",
    "DELETE FROM rollup_minutely WHERE (monitor_id, bucket) IN \
     (SELECT monitor_id, bucket FROM rollup_minutely WHERE bucket < $1 LIMIT $2)",
    "DELETE FROM rollup_hourly WHERE (monitor_id, bucket) IN \
     (SELECT monitor_id, bucket FROM rollup_hourly WHERE bucket < $1 LIMIT $2)",
];

/// The beats of the chunk `[start, end)`. The tests explain this statement.
macro_rules! beats_in_window {
    () => {
        crate::beats::select_beats!("WHERE at >= $1 AND at < $2")
    };
}
#[cfg(test)]
pub(crate) use beats_in_window;

/// The buckets of the source level in the chunk `[start, end)`. The tests
/// explain this statement.
macro_rules! rollups_in_window {
    ($source:expr) => {
        per_level!($source, select_rollups_from!(), " WHERE bucket >= $1 AND bucket < $2")
    };
}
#[cfg(test)]
pub(crate) use rollups_in_window;

/// The rollup and retention steps on one backend: `$conn` is its
/// connection type and `$pool` its pool; the module invoking it defines
/// `begin_exclusive`, which starts a transaction no concurrent run of these
/// jobs can share, and `bounded`, which awaits one statement, within
/// [`crate::ANSWER_WITHIN`] on Postgres. A run can last far longer than one
/// call, so each statement is bounded rather than the whole run.
macro_rules! rollup_steps {
    ($conn:ty, $pool:ty) => {
        async fn watermark(conn: &mut $conn, level: Level) -> Result<Option<i64>> {
            let through =
                sqlx::query_scalar("SELECT through FROM rollup_watermarks WHERE level = $1")
                    .bind(level.name())
                    .fetch_optional(conn);
            bounded(through).await
        }

        async fn set_watermark(conn: &mut $conn, level: Level, through: i64) -> Result<()> {
            let set = sqlx::query(
                "INSERT INTO rollup_watermarks (level, through) VALUES ($1, $2) \
                 ON CONFLICT (level) DO UPDATE SET through = excluded.through",
            )
            .bind(level.name())
            .bind(through)
            .execute(conn);
            bounded(set).await.map(drop)
        }

        /// The earliest time at or after `from` in the level's source.
        async fn earliest_source(conn: &mut $conn, level: Level, from: i64) -> Result<Option<i64>> {
            let sql = match level.source() {
                None => "SELECT MIN(at) FROM beats WHERE at >= $1",
                Some(source) => {
                    per_level!(source, "SELECT MIN(bucket) FROM ", " WHERE bucket >= $1")
                }
            };
            bounded(sqlx::query_scalar(sql).bind(from).fetch_one(conn)).await
        }

        /// The next span of the level to fill, `[start, end)`, skipping time with
        /// nothing to roll up; `None` when the level is filled up to `through`.
        async fn next_window(
            conn: &mut $conn,
            level: Level,
            through: i64,
        ) -> Result<Option<(i64, i64)>> {
            let from = watermark(conn, level).await?;
            if from.is_some_and(|from| from >= through) {
                return Ok(None);
            }
            let next = earliest_source(conn, level, from.unwrap_or(i64::MIN)).await?;
            let start = next.map_or(through, |at| floor(at, level.width_us()).min(through));
            let end =
                start.saturating_add(CHUNK_BUCKETS.saturating_mul(level.width_us())).min(through);
            Ok(Some((start, end)))
        }

        async fn rollups_of_beats(
            conn: &mut $conn,
            width: i64,
            start: i64,
            end: i64,
        ) -> Result<Buckets> {
            let rows =
                bounded(sqlx::query(beats_in_window!()).bind(start).bind(end).fetch_all(conn))
                    .await?;
            let mut buckets = Buckets::new();
            for row in &rows {
                let Some(beat) = decode_beat(row)? else { continue };
                let key = (beat.monitor.as_str().to_owned(), floor(time_to_db(beat.at), width));
                buckets.entry(key).or_default().record(&beat);
            }
            Ok(buckets)
        }

        pub(crate) async fn rollups_of_rollups(
            conn: &mut $conn,
            source: Level,
            width: i64,
            (start, end): (i64, i64),
        ) -> Result<Buckets> {
            let rows =
                sqlx::query(rollups_in_window!(source)).bind(start).bind(end).fetch_all(conn);
            let rows = bounded(rows).await?;
            let mut buckets = Buckets::new();
            for row in &rows {
                let Some((monitor, bucket, rollup)) = decode_source(row, source)? else {
                    continue;
                };
                buckets.entry((monitor, floor(bucket, width))).or_default().merge(&rollup);
            }
            Ok(buckets)
        }

        async fn write_bucket(
            conn: &mut $conn,
            level: Level,
            (monitor, bucket): &(String, i64),
            rollup: &Rollup,
        ) -> Result<()> {
            let latency = json_to_db("latency histogram", rollup.latency.counts().as_slice())?;
            let write = sqlx::query(per_level!(
                level,
                "INSERT INTO ",
                " (monitor_id, bucket, up, down, excluded, latency_total_us, latency) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7) \
                 ON CONFLICT (monitor_id, bucket) DO UPDATE SET up = excluded.up, \
                 down = excluded.down, excluded = excluded.excluded, \
                 latency_total_us = excluded.latency_total_us, latency = excluded.latency"
            ))
            .bind(monitor)
            .bind(bucket)
            .bind(i64::from(rollup.up))
            .bind(i64::from(rollup.down))
            .bind(i64::from(rollup.excluded))
            .bind(micros(rollup.latency_total))
            .bind(latency)
            .execute(conn);
            bounded(write).await.map(drop)
        }

        /// Fills `level` up to `through`, or up to its source level's
        /// watermark when `None`, one transaction per chunk, and returns how
        /// many buckets it wrote.
        pub(crate) async fn roll_level(
            pool: &$pool,
            level: Level,
            through: Option<i64>,
        ) -> Result<u64> {
            let through = match (through, level.source()) {
                (Some(through), _) => through,
                (None, Some(source)) => {
                    let mut conn = pool.acquire().await?;
                    match watermark(&mut conn, source).await? {
                        Some(through) => through,
                        None => return Ok(0),
                    }
                }
                (None, None) => return Ok(0),
            };
            let width = level.width_us();
            let through = floor(through, width);
            let mut written = 0u64;
            loop {
                let mut tx = begin_exclusive(pool).await?;
                let Some((start, end)) = next_window(&mut tx, level, through).await? else {
                    break;
                };
                let buckets = match level.source() {
                    None => rollups_of_beats(&mut tx, width, start, end).await?,
                    Some(source) => {
                        rollups_of_rollups(&mut tx, source, width, (start, end)).await?
                    }
                };
                for (key, rollup) in &buckets {
                    write_bucket(&mut tx, level, key, rollup).await?;
                }
                set_watermark(&mut tx, level, end).await?;
                bounded(tx.commit()).await?;
                written = written.saturating_add(u64::try_from(buckets.len()).unwrap_or(u64::MAX));
                if end >= through {
                    break;
                }
            }
            Ok(written)
        }

        /// Deletes what [`crate::Store::prune`] says, at most `batch` rows
        /// per transaction, so no transaction holds the write lock longer as
        /// the backlog grows. The cutoffs are read once, before the deletes:
        /// a watermark only moves forward, so a stale one deletes less, never
        /// something not yet rolled up.
        pub(crate) async fn prune(
            pool: &$pool,
            now: i64,
            retention: Duration,
            batch: i64,
        ) -> Result<PruneReport> {
            let cutoffs = {
                let mut conn = pool.acquire().await?;
                let cutoff = |keep: i64, rolled: Option<i64>| {
                    now.saturating_sub(keep).min(rolled.unwrap_or(i64::MIN))
                };
                [
                    cutoff(micros(retention), watermark(&mut conn, Level::Minutely).await?),
                    cutoff(KEEP_MINUTELY_US, watermark(&mut conn, Level::Hourly).await?),
                    cutoff(KEEP_HOURLY_US, watermark(&mut conn, Level::Daily).await?),
                ]
            };
            let full = u64::try_from(batch).unwrap_or(u64::MAX);
            // Each table's delete, with its cutoff and the total it counts into.
            let mut deleted = [0u64; 3];
            let tables = super::DELETES.into_iter().zip(cutoffs).zip(&mut deleted);
            for ((sql, cutoff), total) in tables {
                loop {
                    let mut tx = begin_exclusive(pool).await?;
                    let delete = sqlx::query(sql).bind(cutoff).bind(batch).execute(&mut *tx);
                    let rows = bounded(delete).await?.rows_affected();
                    bounded(tx.commit()).await?;
                    *total = total.saturating_add(rows);
                    if rows < full {
                        break;
                    }
                }
            }
            let [beats, minutely, hourly] = deleted;
            Ok(PruneReport { beats, minutely, hourly })
        }
    };
}

pub(super) mod sqlite {
    use std::future::Future;

    use sqlx::{Sqlite, SqliteConnection, SqlitePool, Transaction};

    use super::{
        Buckets, CHUNK_BUCKETS, Duration, KEEP_HOURLY_US, KEEP_MINUTELY_US, Level, PruneReport,
        Result, Rollup, decode_beat, decode_source, floor, json_to_db, micros, time_to_db,
    };

    /// `BEGIN IMMEDIATE`, so a concurrent run waits here instead of failing
    /// to upgrade its read to a write.
    async fn begin_exclusive(pool: &SqlitePool) -> Result<Transaction<'static, Sqlite>> {
        Ok(pool.begin_with("BEGIN IMMEDIATE").await?)
    }

    /// `statement`, unbounded: SQLite is a local file, and waits for a
    /// writer only up to its busy timeout.
    async fn bounded<T>(statement: impl Future<Output = sqlx::Result<T>>) -> Result<T> {
        Ok(statement.await?)
    }

    rollup_steps!(SqliteConnection, SqlitePool);
}

pub(super) mod postgres {
    use std::future::Future;

    use sqlx::{PgConnection, PgPool, Postgres, Transaction};

    use super::{
        Buckets, CHUNK_BUCKETS, Duration, KEEP_HOURLY_US, KEEP_MINUTELY_US, Level, PruneReport,
        Result, Rollup, decode_beat, decode_source, floor, json_to_db, micros, time_to_db,
    };

    /// The key of the advisory lock that runs of the rollup and retention
    /// jobs take, so they run one at a time, as on SQLite.
    pub(crate) const LOCK: i64 = 0x7661_6c79_726f_6c6c; // "valyroll"

    /// A transaction holding the jobs' advisory lock until it ends. Waiting
    /// for the lock fails after the session's `lock_timeout`
    /// ([`crate::LOCK_TIMEOUT`]), so a run never waits forever on another.
    async fn begin_exclusive(pool: &PgPool) -> Result<Transaction<'static, Postgres>> {
        let mut tx = bounded(pool.begin()).await?;
        bounded(sqlx::query("SELECT pg_advisory_xact_lock($1)").bind(LOCK).execute(&mut *tx))
            .await?;
        Ok(tx)
    }

    /// `statement`, or [`crate::Error::NoAnswer`] when the database has not
    /// answered it within [`crate::ANSWER_WITHIN`].
    ///
    /// `statement` is boxed before the returned future is built, as
    /// `pool.begin()` alone is about 25 KB and would otherwise sit inline in
    /// every rollup and retention future.
    fn bounded<T>(
        statement: impl Future<Output = sqlx::Result<T>>,
    ) -> impl Future<Output = Result<T>> {
        crate::within(crate::ANSWER_WITHIN, Box::pin(statement))
    }

    rollup_steps!(PgConnection, PgPool);
}
