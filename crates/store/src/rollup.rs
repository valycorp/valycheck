//! The rollup and retention jobs, and the chart query that reads their output.
//!
//! Raw beats roll up into minutely buckets, minutes into hours and hours into
//! days, each level with core's [`Rollup`] maths. Every level keeps a
//! watermark: all its buckets that start before it are final. A run carries
//! each level from its watermark up to what the level below has finished, in
//! transactions of a bounded number of buckets that each advance the
//! watermark, so an interrupted run resumes where it stopped and a repeated
//! run finds nothing to do.
//!
//! Times are microseconds since the Unix epoch, like every time column, and
//! buckets are aligned to UTC minutes, hours and days.
//!
//! The steps run on one connection, inside the transaction of a chunk, and
//! sqlx has no connection type both drivers share, so `rollup_steps!`
//! compiles them once per backend, into the `sqlite` and `postgres` modules
//! of [`steps`]. The backends differ only in how a run keeps concurrent runs
//! out: each module's `begin_exclusive`.

use std::{collections::BTreeMap, time::Duration};

use jiff::Timestamp;
use valycheck_core::{Beat, LatencyHistogram, MonitorId, Rollup};

use crate::{
    Error, Pool, Result, Store,
    codec::{
        Columns, decode_row, duration_from_db, int_key, json_from_db, json_to_db, text_key,
        time_from_db, time_to_db,
    },
};

const MINUTE_US: i64 = 60_000_000;
const HOUR_US: i64 = 3_600_000_000;
const DAY_US: i64 = 86_400_000_000;

/// How long after a minute ends its beats are rolled up. A beat is stamped
/// when its check starts and stored when the check ends, so a minute's last
/// beats land up to a check timeout after it; a beat stored later than this
/// stays raw and is missing from the rollups.
const SETTLE_US: i64 = 300_000_000;

/// How many buckets of the level being filled one transaction covers.
const CHUNK_BUCKETS: i64 = 60;

/// How many rows of a table one [`Store::prune`] transaction deletes at
/// most, so the write lock it takes is held briefly however large the
/// backlog.
const PRUNE_BATCH: i64 = 10_000;

/// How long minutely buckets are kept: the 24 h chart reads them.
const KEEP_MINUTELY_US: i64 = 2 * DAY_US;

/// How long hourly buckets are kept: the 7 d and 30 d charts read them.
const KEEP_HOURLY_US: i64 = 32 * DAY_US;

/// A rollup level: a table of buckets of one width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Level {
    Minutely,
    Hourly,
    Daily,
}

/// The SQL `$head <table> $tail` for each level's table, as static text.
/// `$head` is a literal or `select_rollups_from!()`.
macro_rules! per_level {
    ($level:expr, $head:expr, $tail:literal) => {
        match $level {
            Level::Minutely => concat!($head, "rollup_minutely", $tail),
            Level::Hourly => concat!($head, "rollup_hourly", $tail),
            Level::Daily => concat!($head, "rollup_daily", $tail),
        }
    };
}

impl Level {
    /// The table holding the level's buckets, as [`per_level!`] names it.
    const fn table(self) -> &'static str {
        match self {
            Self::Minutely => "rollup_minutely",
            Self::Hourly => "rollup_hourly",
            Self::Daily => "rollup_daily",
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Minutely => "minutely",
            Self::Hourly => "hourly",
            Self::Daily => "daily",
        }
    }

    const fn width_us(self) -> i64 {
        match self {
            Self::Minutely => MINUTE_US,
            Self::Hourly => HOUR_US,
            Self::Daily => DAY_US,
        }
    }

    /// The level this one is rolled up from; `None` for raw beats.
    const fn source(self) -> Option<Self> {
        match self {
            Self::Minutely => None,
            Self::Hourly => Some(Self::Minutely),
            Self::Daily => Some(Self::Hourly),
        }
    }
}

/// The span a chart shows, which decides the bucket width it is drawn with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChartRange {
    /// The last 24 hours, in minutely buckets.
    Day,
    /// The last 7 days, in hourly buckets.
    Week,
    /// The last 30 days, in hourly buckets.
    Month,
    /// The last 365 days, in daily buckets.
    Year,
}

impl ChartRange {
    const fn level(self) -> Level {
        match self {
            Self::Day => Level::Minutely,
            Self::Week | Self::Month => Level::Hourly,
            Self::Year => Level::Daily,
        }
    }

    const fn span_us(self) -> i64 {
        match self {
            Self::Day => DAY_US,
            Self::Week => 7 * DAY_US,
            Self::Month => 30 * DAY_US,
            Self::Year => 365 * DAY_US,
        }
    }

    /// The width of the buckets the range is drawn with.
    #[must_use]
    pub fn bucket_width(self) -> Duration {
        Duration::from_micros(self.level().width_us().unsigned_abs())
    }
}

/// The rollup of one monitor over one bucket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bucket {
    /// When the bucket starts; it lasts [`ChartRange::bucket_width`].
    pub start: Timestamp,
    /// The beats in the bucket.
    pub rollup: Rollup,
}

/// How many buckets a [`Store::roll_up`] run wrote, per level.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RollupReport {
    /// Minutely buckets written.
    pub minutely: u64,
    /// Hourly buckets written.
    pub hourly: u64,
    /// Daily buckets written.
    pub daily: u64,
}

/// How many rows a [`Store::prune`] run deleted, per table.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PruneReport {
    /// Raw beats deleted.
    pub beats: u64,
    /// Minutely buckets deleted.
    pub minutely: u64,
    /// Hourly buckets deleted.
    pub hourly: u64,
}

/// The start of the bucket of `width` holding `at`.
fn floor(at: i64, width: i64) -> i64 {
    at.saturating_sub(at.rem_euclid(width))
}

fn micros(duration: Duration) -> i64 {
    i64::try_from(duration.as_micros()).unwrap_or(i64::MAX)
}

fn count(row: &impl Columns, column: &'static str) -> Result<u32> {
    u32::try_from(row.col::<i64>(column)?).map_err(|e| Error::corrupt(column, e))
}

/// `SELECT <the columns decode_rollup reads> FROM `, for [`per_level!`] to
/// name the level's table after: the column list is written once, here,
/// beside the decoder that reads the columns by name.
macro_rules! select_rollups_from {
    () => {
        "SELECT monitor_id, bucket, up, down, excluded, latency_total_us, latency FROM "
    };
}

/// A bucket's key: its monitor and start, unique together.
fn bucket_key(row: &impl Columns) -> Result<String> {
    Ok(format!("{} AND {}", text_key(row, "monitor_id")?, int_key(row, "bucket")?))
}

/// A row of `level`'s table, read with [`select_rollups_from!`].
fn decode_rollup(row: &impl Columns, level: Level) -> Result<(String, i64, Rollup)> {
    decode_row(row, level.table(), bucket_key, |row| {
        let counts: Vec<u32> = json_from_db("latency", &row.col::<String>("latency")?)?;
        let counts = counts.try_into().map_err(|counts: Vec<u32>| {
            Error::corrupt("latency", format!("{} histogram buckets", counts.len()))
        })?;
        let rollup = Rollup {
            up: count(row, "up")?,
            down: count(row, "down")?,
            excluded: count(row, "excluded")?,
            latency_total: duration_from_db("latency_total_us", row.col("latency_total_us")?)?,
            latency: LatencyHistogram::from_counts(counts),
        };
        Ok((row.col("monitor_id")?, row.col("bucket")?, rollup))
    })
}

/// The chart buckets of `level` in `rows`, in order; a row that does not
/// decode is left out (see [`skip_undecodable`]).
fn chart_buckets(rows: &[impl Columns], level: Level) -> Result<Vec<Bucket>> {
    let mut buckets = Vec::with_capacity(rows.len());
    for row in rows {
        let decoded = decode_row(row, level.table(), bucket_key, |row| {
            let (_, start, rollup) = decode_rollup(row, level)?;
            Ok(Bucket { start: time_from_db("bucket", start)?, rollup })
        });
        if let Some(bucket) = skip_undecodable(decoded, level.table(), || bucket_key(row))? {
            buckets.push(bucket);
        }
    }
    Ok(buckets)
}

/// A beat the minutely rollup reads, or `None` when it does not decode
/// (see [`skip_undecodable`]).
fn decode_beat(row: &impl Columns) -> Result<Option<Beat>> {
    skip_undecodable(crate::beats::decode(row), "beats", || int_key(row, "id"))
}

/// A bucket of `level` that the next level's rollup reads, or `None` when
/// it does not decode (see [`skip_undecodable`]).
fn decode_source(row: &impl Columns, level: Level) -> Result<Option<(String, i64, Rollup)>> {
    skip_undecodable(decode_rollup(row, level), level.table(), || bucket_key(row))
}

/// `decoded`, a row of `table` that a rollup or a chart reads: when the
/// row itself does not decode (a value out of range, a histogram of another
/// length), it is logged with its key and left out as `None`. Failing the
/// run instead would fail every later run at the same row, and with the
/// watermark stuck there, stop the rollups and the pruning of beats for
/// good; failing a chart would blank it while the row is kept. Any other
/// error is returned.
fn skip_undecodable<T>(
    decoded: Result<T>,
    table: &'static str,
    key: impl FnOnce() -> Result<String>,
) -> Result<Option<T>> {
    match decoded {
        Ok(value) => Ok(Some(value)),
        Err(e @ (Error::Corrupt { .. } | Error::Db(sqlx::Error::ColumnDecode { .. }))) => {
            let key = key().unwrap_or_else(|e| format!("a key that cannot be read ({e})"));
            tracing::warn!(
                table,
                row = %key,
                error = %e,
                "left out a stored rollup row that does not decode"
            );
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

type Buckets = BTreeMap<(String, i64), Rollup>;

mod steps;

impl Store {
    /// Rolls beats up into minutely, hourly and daily buckets: every minute
    /// that ended a settling delay (5 minutes) before `now`, every hour
    /// whose minutes are all rolled up, and every day whose hours are.
    ///
    /// Resumable and idempotent: each level picks up at its watermark, so a
    /// second run with the same `now` writes nothing.
    ///
    /// A stored beat or bucket that no longer decodes is logged, with its
    /// row's key, and left out of the bucket it would count into; the level
    /// still moves past it.
    ///
    /// # Errors
    ///
    /// When a query fails; the level it was filling keeps its watermark.
    pub async fn roll_up(&self, now: Timestamp) -> Result<RollupReport> {
        let settled = time_to_db(now).saturating_sub(SETTLE_US);
        Ok(RollupReport {
            minutely: self.roll_level(Level::Minutely, Some(settled)).await?,
            hourly: self.roll_level(Level::Hourly, None).await?,
            daily: self.roll_level(Level::Daily, None).await?,
        })
    }

    async fn roll_level(&self, level: Level, through: Option<i64>) -> Result<u64> {
        match &self.pool {
            Pool::Sqlite(pool) => steps::sqlite::roll_level(pool, level, through).await,
            Pool::Postgres(pool) => steps::postgres::roll_level(pool, level, through).await,
        }
    }

    /// Deletes raw beats older than `retention`, minutely buckets older
    /// than 2 days and hourly buckets older than 32 days, never anything
    /// that is not yet rolled up into the next level. Daily buckets are kept.
    ///
    /// Deletes in transactions of a bounded number of rows, so writers
    /// never wait on one long delete.
    ///
    /// # Errors
    ///
    /// When a query fails.
    pub async fn prune(&self, now: Timestamp, retention: Duration) -> Result<PruneReport> {
        self.prune_in_batches(now, retention, PRUNE_BATCH).await
    }

    async fn prune_in_batches(
        &self,
        now: Timestamp,
        retention: Duration,
        batch: i64,
    ) -> Result<PruneReport> {
        let now = time_to_db(now);
        match &self.pool {
            Pool::Sqlite(pool) => steps::sqlite::prune(pool, now, retention, batch).await,
            Pool::Postgres(pool) => steps::postgres::prune(pool, now, retention, batch).await,
        }
    }

    /// The monitor's buckets for a chart of `range` ending at `now`,
    /// oldest first, read from the rollup tables only. A bucket with no
    /// beats is absent, and the most recent stretch, not yet rolled up into
    /// the range's level, is missing.
    ///
    /// A stored bucket that no longer decodes (a histogram of another
    /// length, a count out of range) is logged with its row's key and left
    /// out, as the rollup job does: failing the
    /// chart instead would blank it for as long as the bucket is kept, for
    /// good at the daily level.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn rollups(
        &self,
        id: &MonitorId,
        range: ChartRange,
        now: Timestamp,
    ) -> Result<Vec<Bucket>> {
        self.bounded(async {
            let level = range.level();
            let from = floor(time_to_db(now).saturating_sub(range.span_us()), level.width_us());
            let sql = per_level!(
                level,
                select_rollups_from!(),
                " WHERE monitor_id = $1 AND bucket >= $2 ORDER BY bucket"
            );
            with_pool!(self, pool => {
                let rows = sqlx::query(sql).bind(id.as_str()).bind(from).fetch_all(pool).await?;
                chart_buckets(&rows, level)
            })
        })
        .await
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use valycheck_core::{Beat, Health, Outcome, Verdict};

    use super::*;
    use crate::{
        codec::health_to_db,
        monitors::tests::tcp,
        test_support::{TestDb, concurrently},
    };

    /// 2026-01-01T00:00:00Z.
    const T0: i64 = 1_767_225_600_000_000;
    const SECOND_US: i64 = 1_000_000;

    fn at(us: i64) -> Timestamp {
        Timestamp::from_microsecond(us).unwrap()
    }

    /// Beats from T0 to `end`: monitor `a` every `step_s` seconds, off the
    /// minute, with failures, retries, a maintenance day, pauses and a
    /// three-day gap; monitor `b` every five steps, always up.
    fn synthetic(end: i64, step_s: usize) -> Vec<Beat> {
        let mut beats = Vec::new();
        let start = T0.saturating_add(7 * SECOND_US);
        let times = (start..end).step_by(step_s.saturating_mul(1_000_000));
        for (n, t) in (0u64..).zip(times) {
            let day = t.saturating_sub(T0) / DAY_US;
            if !(40..43).contains(&day) {
                beats.push(beat_a(n, t, day));
            }
            if n.is_multiple_of(5) {
                beats.push(Beat {
                    monitor: MonitorId::new("b"),
                    at: at(t),
                    outcome: Outcome {
                        verdict: Verdict::Up,
                        latency: Some(Duration::from_millis(200)),
                        cert_expires_at: None,
                    },
                    health: Health::Up,
                });
            }
        }
        beats
    }

    fn beat_a(n: u64, t: i64, day: i64) -> Beat {
        let fails = n.is_multiple_of(17);
        let health = if day == 10 {
            Health::Maintenance
        } else if n.is_multiple_of(101) {
            Health::Paused
        } else if fails {
            if n.is_multiple_of(34) { Health::Pending { attempt: 1 } } else { Health::Down }
        } else {
            Health::Up
        };
        let verdict =
            if fails { Verdict::Down { reason: "timeout".to_owned() } } else { Verdict::Up };
        Beat {
            monitor: MonitorId::new("a"),
            at: at(t),
            outcome: Outcome {
                verdict,
                latency: (!n.is_multiple_of(13))
                    .then(|| Duration::from_millis((n % 50).saturating_add(1))),
                cert_expires_at: None,
            },
            health,
        }
    }

    async fn seeded(db: &TestDb, beats: &[Beat]) -> Store {
        let store = db.fresh().await;
        store.insert_monitor(&tcp("a")).await.unwrap();
        store.insert_monitor(&tcp("b")).await.unwrap();
        let sql = "INSERT INTO beats (monitor_id, at, message, latency_us, health, attempt) \
                   VALUES ($1, $2, $3, $4, $5, $6)";
        with_pool!(store, pool => {
            let mut tx = pool.begin().await.unwrap();
            for beat in beats {
                let (health, attempt) = health_to_db(beat.health);
                let message = match &beat.outcome.verdict {
                    Verdict::Up => None,
                    Verdict::Down { reason } => Some(reason.as_str()),
                };
                sqlx::query(sql)
                    .bind(beat.monitor.as_str())
                    .bind(time_to_db(beat.at))
                    .bind(message)
                    .bind(beat.outcome.latency.map(micros))
                    .bind(health)
                    .bind(attempt)
                    .execute(&mut *tx)
                    .await
                    .unwrap();
            }
            tx.commit().await.unwrap();
        });
        store
    }

    /// What a level should hold: the beats in `[from, through)` rolled up
    /// directly into buckets of `width`.
    fn expected(beats: &[Beat], width: i64, from: i64, through: i64) -> Buckets {
        let mut buckets = Buckets::new();
        for beat in beats {
            let bucket = floor(time_to_db(beat.at), width);
            if (from..through).contains(&bucket) {
                let key = (beat.monitor.as_str().to_owned(), bucket);
                buckets.entry(key).or_default().record(beat);
            }
        }
        buckets
    }

    async fn stored(store: &Store, level: Level) -> Buckets {
        let (width, all) = (level.width_us(), (i64::MIN, i64::MAX));
        match &store.pool {
            Pool::Sqlite(pool) => {
                let mut conn = pool.acquire().await.unwrap();
                steps::sqlite::rollups_of_rollups(&mut conn, level, width, all).await.unwrap()
            }
            Pool::Postgres(pool) => {
                let mut conn = pool.acquire().await.unwrap();
                steps::postgres::rollups_of_rollups(&mut conn, level, width, all).await.unwrap()
            }
        }
    }

    async fn all_levels(store: &Store) -> [Buckets; 3] {
        [
            stored(store, Level::Minutely).await,
            stored(store, Level::Hourly).await,
            stored(store, Level::Daily).await,
        ]
    }

    fn of_monitor(buckets: &Buckets, monitor: &str) -> Vec<Bucket> {
        buckets
            .iter()
            .filter(|((m, _), _)| m == monitor)
            .map(|((_, start), rollup)| Bucket { start: at(*start), rollup: *rollup })
            .collect()
    }

    async fn raw_beats(store: &Store) -> i64 {
        with_pool!(store, pool => {
            sqlx::query_scalar("SELECT COUNT(*) FROM beats").fetch_one(pool).await.unwrap()
        })
    }

    store_tests! {
        async fn synthetic_months_roll_up_and_prune(db) {
            let now = T0 + 75 * DAY_US;
            let beats = synthetic(now, 300);
            let store = seeded(db, &beats).await;
            let minutes = floor(now - SETTLE_US, MINUTE_US);
            let hours = floor(minutes, HOUR_US);
            let whole_days = floor(hours, DAY_US);

            let report = store.roll_up(at(now)).await.unwrap();
            let want = [
                expected(&beats, MINUTE_US, i64::MIN, minutes),
                expected(&beats, HOUR_US, i64::MIN, hours),
                expected(&beats, DAY_US, i64::MIN, whole_days),
            ];
            assert_eq!(all_levels(&store).await, want);
            let lens = want.each_ref().map(|level| u64::try_from(level.len()).unwrap());
            assert_eq!(report, RollupReport { minutely: lens[0], hourly: lens[1], daily: lens[2] });
            // The maintenance day counts no uptime; the gap has no buckets.
            let day = |d: i64| want[2].get(&("a".to_owned(), T0.saturating_add(d.saturating_mul(DAY_US))));
            assert_eq!(day(10).unwrap().uptime_percent(), None);
            assert!(day(41).is_none() && day(39).is_some() && day(43).is_some());

            let year = store.rollups(&MonitorId::new("a"), ChartRange::Year, at(now)).await.unwrap();
            assert_eq!(year, of_monitor(&want[2], "a"));
            let since = floor(now - DAY_US, MINUTE_US);
            let day_chart = store.rollups(&MonitorId::new("b"), ChartRange::Day, at(now)).await;
            assert_eq!(
                day_chart.unwrap(),
                of_monitor(&expected(&beats, MINUTE_US, since, minutes), "b")
            );

            let retention = Duration::from_hours(720);
            let report = store.prune(at(now), retention).await.unwrap();
            let old = beats.iter().filter(|b| time_to_db(b.at) < now - 30 * DAY_US).count();
            assert_eq!(report.beats, u64::try_from(old).unwrap());
            assert_eq!(raw_beats(&store).await, i64::try_from(beats.len().saturating_sub(old)).unwrap());
            let kept = [
                expected(&beats, MINUTE_US, now - KEEP_MINUTELY_US, minutes),
                expected(&beats, HOUR_US, now - KEEP_HOURLY_US, hours),
                want[2].clone(),
            ];
            assert_eq!(all_levels(&store).await, kept);
            let month = store.rollups(&MonitorId::new("a"), ChartRange::Month, at(now)).await.unwrap();
            let since = floor(now - 30 * DAY_US, HOUR_US);
            assert_eq!(month, of_monitor(&expected(&beats, HOUR_US, since, hours), "a"));

            // Running either job again changes nothing.
            assert_eq!(store.roll_up(at(now)).await.unwrap(), RollupReport::default());
            assert_eq!(store.prune(at(now), retention).await.unwrap(), PruneReport::default());
            assert_eq!(all_levels(&store).await, kept);
        }

        async fn interrupted_runs_resume_to_the_same_rollups(db) {
            let now = T0 + 60 * DAY_US;
            let beats = synthetic(now, 900);
            let once = seeded(db, &beats).await;
            once.roll_up(at(now)).await.unwrap();
            let stepwise = seeded(db, &beats).await;
            for t in [T0, T0 + 20 * DAY_US + 7 * MINUTE_US, T0 + 41 * DAY_US + 1, now - HOUR_US, now] {
                stepwise.roll_up(at(t)).await.unwrap();
            }
            assert_eq!(all_levels(&stepwise).await, all_levels(&once).await);
        }

        async fn charts_read_only_rollups(db) {
            let now = T0 + 3 * DAY_US;
            let beats = synthetic(now, 60);
            let store = seeded(db, &beats).await;
            let a = MonitorId::new("a");
            // Nothing is rolled up yet, so nothing is charted or pruned.
            assert_eq!(store.rollups(&a, ChartRange::Day, at(now)).await.unwrap(), []);
            assert_eq!(store.prune(at(now), Duration::ZERO).await.unwrap(), PruneReport::default());

            store.roll_up(at(now)).await.unwrap();
            let mut charts = Vec::new();
            for range in [ChartRange::Day, ChartRange::Week, ChartRange::Month, ChartRange::Year] {
                charts.push(store.rollups(&a, range, at(now)).await.unwrap());
            }
            assert!(charts.iter().all(|chart| !chart.is_empty()));
            with_pool!(store, pool => {
            sqlx::query("DELETE FROM beats").execute(pool).await.unwrap();
        });
            for (range, chart) in
                [ChartRange::Day, ChartRange::Week, ChartRange::Month, ChartRange::Year]
                    .into_iter()
                    .zip(&charts)
            {
                assert_eq!(&store.rollups(&a, range, at(now)).await.unwrap(), chart);
            }
            assert_eq!(ChartRange::Week.bucket_width(), Duration::from_secs(3_600));
        }

        async fn prune_keeps_beats_not_yet_rolled_up(db) {
            let beats = synthetic(T0 + 10 * DAY_US, 600);
            let store = seeded(db, &beats).await;
            store.roll_up(at(T0 + 2 * DAY_US)).await.unwrap();
            store.prune(at(T0 + 10 * DAY_US), Duration::ZERO).await.unwrap();
            let rolled = floor(T0 + 2 * DAY_US - SETTLE_US, MINUTE_US);
            let unrolled = beats.iter().filter(|b| time_to_db(b.at) >= rolled).count();
            assert_eq!(raw_beats(&store).await, i64::try_from(unrolled).unwrap());
        }

        async fn a_backlog_larger_than_a_batch_is_pruned_whole(db) {
            const BATCH: i64 = 100;
            let now = T0 + 3 * DAY_US;
            let beats = synthetic(now, 60);
            let retention = Duration::from_hours(24);
            let once = seeded(db, &beats).await;
            once.roll_up(at(now)).await.unwrap();
            let pruned = once.prune_in_batches(at(now), retention, i64::MAX).await.unwrap();

            let batched = seeded(db, &beats).await;
            batched.roll_up(at(now)).await.unwrap();
            let report = batched.prune_in_batches(at(now), retention, BATCH).await.unwrap();
            let more = u64::try_from(BATCH).unwrap();
            assert!(report.beats > more && report.minutely > more, "{report:?}");
            assert_eq!(report, pruned);
            let left: (i64, i64) = with_pool!(batched, pool => {
                let beats = sqlx::query_scalar("SELECT COUNT(*) FROM beats WHERE at < $1")
                    .bind(now - DAY_US)
                    .fetch_one(pool)
                    .await
                    .unwrap();
                let minutely =
                    sqlx::query_scalar("SELECT COUNT(*) FROM rollup_minutely WHERE bucket < $1")
                        .bind(now - KEEP_MINUTELY_US)
                        .fetch_one(pool)
                        .await
                        .unwrap();
                (beats, minutely)
            });
            assert_eq!(left, (0, 0));
            assert_eq!(all_levels(&batched).await, all_levels(&once).await);
            assert_eq!(raw_beats(&batched).await, raw_beats(&once).await);
        }

        async fn racing_runs_of_either_job_add_up_to_one_run(db) {
            const RUNS: usize = 4;
            let now = T0 + 3 * DAY_US;
            let beats = synthetic(now, 60);
            let retention = Duration::from_hours(24);
            let once = seeded(db, &beats).await;
            let rolled = once.roll_up(at(now)).await.unwrap();
            let pruned = once.prune(at(now), retention).await.unwrap();
            assert_ne!(rolled, RollupReport::default());
            assert_ne!(pruned, PruneReport::default());

            let raced = seeded(db, &beats).await;
            let rolls = concurrently(RUNS, |_| {
                let store = raced.clone();
                async move { store.roll_up(at(now)).await.unwrap() }
            })
            .await;
            let total = rolls.iter().fold(RollupReport::default(), |sum, run| RollupReport {
                minutely: sum.minutely.saturating_add(run.minutely),
                hourly: sum.hourly.saturating_add(run.hourly),
                daily: sum.daily.saturating_add(run.daily),
            });
            assert_eq!(total, rolled, "no bucket is written twice: {rolls:?}");
            let prunes = concurrently(RUNS, |_| {
                let store = raced.clone();
                async move { store.prune(at(now), retention).await.unwrap() }
            })
            .await;
            let total = prunes.iter().fold(PruneReport::default(), |sum, run| PruneReport {
                beats: sum.beats.saturating_add(run.beats),
                minutely: sum.minutely.saturating_add(run.minutely),
                hourly: sum.hourly.saturating_add(run.hourly),
            });
            assert_eq!(total, pruned, "{prunes:?}");
            assert_eq!(all_levels(&raced).await, all_levels(&once).await);
            assert_eq!(raw_beats(&raced).await, raw_beats(&once).await);
        }

        async fn a_row_that_does_not_decode_is_left_out_and_the_jobs_move_past_it(db) {
            let end = T0 + 3 * HOUR_US;
            let beats = synthetic(end, 60);
            let store = seeded(db, &beats).await;
            // A beat in the first minute whose certificate expiry is past
            // jiff's range, and a minutely bucket of `b`, in a minute with no
            // beat of `b` to overwrite it, whose histogram has 2 buckets.
            let (health, attempt) = health_to_db(Health::Up);
            let beat = "INSERT INTO beats (monitor_id, at, cert_expires_at, health, attempt) \
                        VALUES ('a', $1, $2, $3, $4)";
            let bucket = "INSERT INTO rollup_minutely (monitor_id, bucket, up, down, excluded, \
                          latency_total_us, latency) VALUES ('b', $1, 1, 0, 0, 5, '[1, 2]')";
            with_pool!(store, pool => {
                sqlx::query(beat)
                    .bind(T0 + 30 * SECOND_US)
                    .bind(i64::MAX)
                    .bind(health)
                    .bind(attempt)
                    .execute(pool)
                    .await
                    .unwrap();
                sqlx::query(bucket).bind(T0 + MINUTE_US).execute(pool).await.unwrap();
            });

            let now = end + SETTLE_US;
            let report = store.roll_up(at(now)).await.unwrap();
            let minutes = floor(end, MINUTE_US);
            let want = [
                expected(&beats, MINUTE_US, i64::MIN, minutes),
                expected(&beats, HOUR_US, i64::MIN, end),
            ];
            assert_eq!(report.hourly, 6, "three hours of two monitors: {report:?}");
            assert_eq!([stored(&store, Level::Minutely).await, stored(&store, Level::Hourly).await], want);

            // Both bad rows are behind the watermarks, so prune deletes them
            // with everything else rolled up.
            let pruned = store.prune(at(T0 + 10 * DAY_US), Duration::ZERO).await.unwrap();
            assert_eq!(pruned.beats, u64::try_from(beats.len()).unwrap().saturating_add(1));
            assert_eq!(raw_beats(&store).await, 0);
            let bad_left: i64 = with_pool!(store, pool => {
                sqlx::query_scalar("SELECT COUNT(*) FROM rollup_minutely WHERE latency = '[1, 2]'")
                    .fetch_one(pool)
                    .await
                    .unwrap()
            });
            assert_eq!(bad_left, 0);
            store.close().await;
        }

        async fn a_bad_histogram_is_left_out_of_the_chart(db) {
            let store = db.fresh().await;
            store.insert_monitor(&tcp("a")).await.unwrap();
            let sql = "INSERT INTO rollup_daily (monitor_id, bucket, up, down, excluded, \
                       latency_total_us, latency) VALUES ('a', $1, $2, 0, 0, 5, $3)";
            let good = serde_json::to_string(LatencyHistogram::default().counts().as_slice()).unwrap();
            // A wrong-length latency array, as a release that changes the
            // histogram's buckets would leave behind, between two good days.
            let days = [(T0 - 2 * DAY_US, 3_i64, good.as_str()), (T0 - DAY_US, 1, "[1, 2]"), (T0, 2, good.as_str())];
            with_pool!(store, pool => {
                for (bucket, up, latency) in days {
                    sqlx::query(sql).bind(bucket).bind(up).bind(latency).execute(pool).await.unwrap();
                }
            });

            let chart = store.rollups(&MonitorId::new("a"), ChartRange::Year, at(T0)).await.unwrap();
            let drawn: Vec<(Timestamp, u32)> = chart.iter().map(|b| (b.start, b.rollup.up)).collect();
            assert_eq!(drawn, [(at(T0 - 2 * DAY_US), 3), (at(T0), 2)]);
        }
    }

    /// On Postgres, a run that cannot get the jobs' advisory lock, held by
    /// another run, fails after the lock timeout instead of waiting forever.
    /// Run by the crate's Postgres test.
    pub(crate) async fn a_run_blocked_on_the_lock_gives_up(db: &TestDb) {
        let store = db.fresh().await;
        let Pool::Postgres(pool) = &store.pool else { panic!("not Postgres") };
        let mut other = pool.begin().await.unwrap();
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(steps::postgres::LOCK)
            .execute(&mut *other)
            .await
            .unwrap();
        let started = std::time::Instant::now();
        let err = store.roll_up(at(T0)).await.unwrap_err();
        assert!(started.elapsed() >= crate::LOCK_TIMEOUT, "gave up early: {err}");
        let lock_timeout = |e: &Error| match e {
            Error::Db(sqlx::Error::Database(e)) => e.code().as_deref() == Some("55P03"),
            _ => false,
        };
        assert!(lock_timeout(&err), "{err}");
        other.rollback().await.unwrap();
        store.roll_up(at(T0)).await.unwrap();
        store.close().await;
    }

    /// The lines of SQLite's query plan for `sql`, bound to `from` and `to`.
    async fn plan(pool: &sqlx::SqlitePool, sql: &str, from: i64, to: i64) -> Vec<String> {
        use sqlx::Row;

        sqlx::query(sqlx::AssertSqlSafe(format!("EXPLAIN QUERY PLAN {sql}")))
            .bind(from)
            .bind(to)
            .fetch_all(pool)
            .await
            .unwrap()
            .iter()
            .map(|row| row.get("detail"))
            .collect()
    }

    /// The jobs filter by time across every monitor, so each of their range
    /// reads and deletes is answered by the index that starts with the time,
    /// not by a scan of the table or of `beats_monitor_at`. Only SQLite can
    /// be asked for its plan; the migrations give Postgres the same indexes.
    #[tokio::test]
    async fn the_jobs_queries_search_by_time() {
        let (store, _dir) = crate::test_support::fresh().await;
        let Pool::Sqlite(pool) = &store.pool else { panic!("not SQLite") };
        let minute = T0.saturating_add(MINUTE_US);
        let plans = [
            (plan(pool, steps::beats_in_window!(), T0, minute).await, "beats_at"),
            (
                plan(pool, steps::rollups_in_window!(Level::Minutely), T0, minute).await,
                "rollup_minutely_bucket",
            ),
            (
                plan(pool, steps::rollups_in_window!(Level::Hourly), T0, minute).await,
                "rollup_hourly_bucket",
            ),
            (plan(pool, steps::DELETES[0], T0, PRUNE_BATCH).await, "beats_at"),
            (plan(pool, steps::DELETES[1], T0, PRUNE_BATCH).await, "rollup_minutely_bucket"),
            (plan(pool, steps::DELETES[2], T0, PRUNE_BATCH).await, "rollup_hourly_bucket"),
        ];
        for (lines, index) in plans {
            assert!(
                lines.iter().any(|line| line.contains(index)),
                "no search on {index}: {lines:#?}"
            );
            assert!(
                lines
                    .iter()
                    .all(|line| !line.contains("SCAN") && !line.contains("beats_monitor_at")),
                "a scan: {lines:#?}"
            );
        }
        store.close().await;
    }
}
