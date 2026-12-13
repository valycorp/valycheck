//! Backups: `valycheck backup <path>` and the scheduled backup job.
//!
//! Both copy the live database with [`Store::backup`], so neither stops the
//! monitor. Scheduled backups are off unless `VALYCHECK_BACKUP_INTERVAL` is
//! set; they go to `<data_dir>/backups` as `valycheck-<UTC time>.db`, and
//! after each one only the newest `VALYCHECK_BACKUP_KEEP` are kept.
//!
//! Both are for the SQLite store only: a Postgres store is backed up with
//! Postgres's own tools (`pg_dump`), so both refuse one up front.

use std::{
    error::Error,
    io,
    num::NonZero,
    path::{Path, PathBuf},
    time::Duration,
};

use jiff::Timestamp;
use tokio::time::{Instant, MissedTickBehavior};
use tokio_util::sync::CancellationToken;
use valycheck_store::{Database, Store};

use crate::{config::Settings, store::open_existing_sqlite};

/// Why backups are refused with a Postgres store.
const NOT_POSTGRES: &str = "backups are made of the SQLite store only; \
                            back up a Postgres store with pg_dump";

/// The scheduled backups' directory, inside the data directory.
pub const DIR: &str = "backups";

/// A scheduled backup's file name is `PREFIX`, its UTC time in `TIME`
/// format, then `SUFFIX`, so names sort by time.
const PREFIX: &str = "valycheck-";
const TIME: &str = "%Y%m%dT%H%M%SZ";
const SUFFIX: &str = ".db";
/// What [`Store::backup`] appends to a backup's name while writing it.
const PARTIAL: &str = ".partial";

/// Runs `valycheck backup <dest>`: copies the SQLite database to `dest`,
/// which must not exist.
///
/// # Errors
///
/// When the store is Postgres, there is no SQLite database, it cannot be
/// opened, or the backup fails.
#[tokio::main(flavor = "current_thread")]
pub async fn once(database: &Database, dest: &Path) -> Result<(), Box<dyn Error>> {
    let Database::Sqlite(db) = database else {
        return Err(NOT_POSTGRES.into());
    };
    let store = open_existing_sqlite(db).await?;
    let result = store.backup(dest).await;
    store.close().await;
    Ok(result?)
}

/// Refuses scheduled backups of a Postgres store, at startup rather than
/// as a failure every interval.
///
/// # Errors
///
/// When `VALYCHECK_BACKUP_INTERVAL` is set with a Postgres store.
pub fn check(settings: &Settings) -> Result<(), String> {
    match (&settings.backup.backup_interval, settings.database()) {
        (Some(_), Database::Postgres(_)) => {
            Err(format!("VALYCHECK_BACKUP_INTERVAL: {NOT_POSTGRES}"))
        }
        _ => Ok(()),
    }
}

/// The scheduled backups job when `settings` asks for one, for the caller
/// to run and join; it stops on `shutdown`.
pub fn job(
    settings: &Settings,
    store: &Store,
    shutdown: &CancellationToken,
) -> Option<impl Future<Output = ()> + Send + 'static> {
    let every = settings.backup.backup_interval.as_ref()?;
    let dir = settings.data_dir.join(DIR);
    let keep = settings.backup.backup_keep;
    tracing::info!(every = %every, dir = %dir.display(), keep = keep.get(), "scheduled backups on");
    Some(scheduled(store.clone(), dir, every.as_duration(), keep, shutdown.clone()))
}

/// Backs up into `dir` every `every`, keeping the newest `keep`, until
/// `shutdown`. The first one is due `every` after the newest scheduled
/// backup already in `dir` (at once when there is none), not after the
/// process started, so a process restarted more often than `every` still
/// backs up every `every`. A backup cut short by shutdown
/// leaves nothing: [`Store::backup`] removes its `.partial` file when it is
/// dropped. Only a process that dies without running that, such as on a
/// `SIGKILL`, leaves one, and the next run's rotation deletes those.
async fn scheduled(
    store: Store,
    dir: PathBuf,
    every: Duration,
    keep: NonZero<usize>,
    shutdown: CancellationToken,
) {
    let first = first_due(newest_backup(&dir).await, every, Timestamp::now());
    if !first.is_zero() {
        tracing::info!(in_ = ?first, "next scheduled backup");
    }
    let start = Instant::now();
    let mut ticks = tokio::time::interval_at(start.checked_add(first).unwrap_or(start), every);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            () = shutdown.cancelled() => return,
            _ = ticks.tick() => {}
        }
        tokio::select! {
            () = shutdown.cancelled() => return,
            () = run_once(&store, &dir, keep, Timestamp::now()) => {}
        }
    }
}

/// How long after `now` the first scheduled backup is due: `every` after
/// `newest`, the newest scheduled backup's time, or at once when there is
/// none or it is older than that. One stamped in the future, by a clock
/// that was ahead, counts as made now.
fn first_due(newest: Option<Timestamp>, every: Duration, now: Timestamp) -> Duration {
    let Some(newest) = newest else { return Duration::ZERO };
    let age = Duration::try_from(now.duration_since(newest)).unwrap_or(Duration::ZERO);
    every.saturating_sub(age)
}

/// The time of the newest scheduled backup in `dir`, if any; a directory
/// that cannot be read has none (the backup will create or report it).
async fn newest_backup(dir: &Path) -> Option<Timestamp> {
    let mut entries = tokio::fs::read_dir(dir).await.ok()?;
    let mut newest = None;
    while let Ok(Some(entry)) = entries.next_entry().await {
        let time = entry.file_name().to_str().and_then(backup_time);
        newest = newest.max(time);
    }
    newest
}

/// One backup at `now`, then the rotation; a failure is logged and the
/// next run tries again.
async fn run_once(store: &Store, dir: &Path, keep: NonZero<usize>, now: Timestamp) {
    match backup_into(store, dir, now).await {
        Ok(path) => tracing::info!(path = %path.display(), "backed up"),
        Err(e) => {
            tracing::error!(error = %e, "scheduled backup failed");
            return;
        }
    }
    match rotate(dir, keep).await {
        Ok(0) => {}
        Ok(n) => tracing::info!(deleted = n, "old backups deleted"),
        Err(e) => tracing::error!(error = %e, "rotating backups failed"),
    }
}

/// Backs up into a new file in `dir` named for `now`.
async fn backup_into(store: &Store, dir: &Path, now: Timestamp) -> Result<PathBuf, Box<dyn Error>> {
    tokio::fs::create_dir_all(dir)
        .await
        .map_err(|e| format!("cannot create the backup directory {}: {e}", dir.display()))?;
    let path = dir.join(format!("{PREFIX}{}{SUFFIX}", now.strftime(TIME)));
    store.backup(&path).await?;
    Ok(path)
}

/// Deletes all but the newest `keep` scheduled backups in `dir`, and any
/// `.partial` one left by an interrupted run; returns how many it deleted.
/// Other files are left alone.
async fn rotate(dir: &Path, keep: NonZero<usize>) -> Result<usize, String> {
    let unreadable =
        |e: io::Error| format!("cannot read the backup directory {}: {e}", dir.display());
    let mut backups = Vec::new();
    let mut partial = Vec::new();
    let mut entries = tokio::fs::read_dir(dir).await.map_err(unreadable)?;
    while let Some(entry) = entries.next_entry().await.map_err(unreadable)? {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if is_backup(name) {
            backups.push(name.to_owned());
        } else if is_partial(name) {
            partial.push(name.to_owned());
        }
    }
    let doomed: Vec<String> = expired(backups, keep).into_iter().chain(partial).collect();
    for name in &doomed {
        let path = dir.join(name);
        tokio::fs::remove_file(&path)
            .await
            .map_err(|e| format!("cannot delete the old backup {}: {e}", path.display()))?;
    }
    Ok(doomed.len())
}

/// Whether `name` is the copy of an unfinished scheduled backup: the
/// backup's name, a tag the store adds so concurrent runs never share one,
/// and `PARTIAL` (`<backup>.<tag>.partial`). The untagged
/// `<backup>.partial` that older versions left is one too.
fn is_partial(name: &str) -> bool {
    name.strip_suffix(PARTIAL).is_some_and(|rest| {
        is_backup(rest) || rest.rsplit_once('.').is_some_and(|(backup, _tag)| is_backup(backup))
    })
}

/// Whether `name` is a scheduled backup's file name.
fn is_backup(name: &str) -> bool {
    backup_time(name).is_some()
}

/// The UTC time in a scheduled backup's file name `name`, or `None` when
/// it is not one.
fn backup_time(name: &str) -> Option<Timestamp> {
    let time = name.strip_prefix(PREFIX)?.strip_suffix(SUFFIX)?;
    let datetime = jiff::fmt::strtime::parse(TIME, time).ok()?.to_datetime().ok()?;
    jiff::tz::TimeZone::UTC.to_timestamp(datetime).ok()
}

/// The backup names to delete so the newest `keep` remain: the oldest,
/// since names sort by time.
fn expired(mut names: Vec<String>, keep: NonZero<usize>) -> Vec<String> {
    names.sort_unstable();
    names.truncate(names.len().saturating_sub(keep.get()));
    names
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DB_FILE;

    fn sqlite(data: &tempfile::TempDir) -> Database {
        Database::Sqlite(data.path().join(DB_FILE))
    }

    fn keep(n: usize) -> NonZero<usize> {
        NonZero::new(n).unwrap()
    }

    fn at(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    #[test]
    fn the_oldest_expire_first() {
        let names = [
            "valycheck-20260103T000000Z.db",
            "valycheck-20260101T000000Z.db",
            "valycheck-20260102T000000Z.db",
        ]
        .map(str::to_owned)
        .to_vec();
        assert_eq!(
            expired(names, keep(1)),
            ["valycheck-20260101T000000Z.db", "valycheck-20260102T000000Z.db"]
        );
        assert_eq!(expired(vec!["valycheck-20260101T000000Z.db".to_owned()], keep(1)), [""; 0]);
    }

    #[test]
    fn only_scheduled_backup_names_count() {
        assert!(is_backup("valycheck-20261129T150000Z.db"));
        for other in [
            "valycheck.db",
            "valycheck-latest.db",
            "valycheck-20261129T150000Z.db.partial",
            "mine-20261129T150000Z.db",
        ] {
            assert!(!is_backup(other), "{other}");
        }
    }

    #[test]
    fn unfinished_scheduled_backups_are_partial() {
        for partial in [
            "valycheck-20261129T150000Z.db.partial",
            "valycheck-20261129T150000Z.db.4242-0.partial",
        ] {
            assert!(is_partial(partial), "{partial}");
        }
        for other in [
            "valycheck-20261129T150000Z.db",
            "mine.db.4242-0.partial",
            "valycheck-latest.db.4242-0.partial",
            "notes.partial",
        ] {
            assert!(!is_partial(other), "{other}");
        }
    }

    #[tokio::test]
    async fn scheduled_runs_keep_the_newest_n() {
        let data = tempfile::tempdir().unwrap();
        let store = Store::open(&data.path().join(DB_FILE)).await.unwrap();
        let dir = data.path().join(DIR);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("notes.txt"), "mine").unwrap();
        std::fs::write(dir.join("valycheck-20250101T000000Z.db.partial"), "crash").unwrap();
        std::fs::write(dir.join("valycheck-20250102T000000Z.db.7-0.partial"), "crash").unwrap();

        for minute in 0..5 {
            run_once(&store, &dir, keep(3), at(&format!("2026-11-29T15:0{minute}:00Z"))).await;
        }

        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                "notes.txt",
                "valycheck-20261129T150200Z.db",
                "valycheck-20261129T150300Z.db",
                "valycheck-20261129T150400Z.db",
            ]
        );
        let newest = Store::open(&dir.join("valycheck-20261129T150400Z.db")).await.unwrap();
        newest.close().await;
        store.close().await;
    }

    #[test]
    fn backing_up_without_a_database_fails_and_creates_nothing() {
        let data = tempfile::tempdir().unwrap();
        let dest = data.path().join("copy.db");
        let err = once(&sqlite(&data), &dest).unwrap_err();
        assert!(err.to_string().contains("no database"), "{err}");
        assert!(!data.path().join(DB_FILE).exists());
        assert!(!dest.exists());
    }

    #[test]
    fn backing_up_copies_the_data_dir_database() {
        let data = tempfile::tempdir().unwrap();
        let dest = data.path().join("copy.db");
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let store = Store::open(&data.path().join(DB_FILE)).await.unwrap();
            store.close().await;
        });
        once(&sqlite(&data), &dest).unwrap();
        assert!(dest.exists());
        assert!(once(&sqlite(&data), &dest).is_err(), "an existing file is not overwritten");
    }

    #[test]
    fn the_first_backup_is_due_an_interval_after_the_newest() {
        let hour = Duration::from_hours(1);
        let now = at("2026-12-13T12:00:00Z");
        assert_eq!(first_due(None, hour, now), Duration::ZERO);
        assert_eq!(first_due(Some(at("2026-12-13T10:00:00Z")), hour, now), Duration::ZERO);
        assert_eq!(first_due(Some(at("2026-12-13T11:40:00Z")), hour, now), Duration::from_mins(40));
        // Stamped ahead of the clock: as if made now.
        assert_eq!(first_due(Some(at("2026-12-13T13:00:00Z")), hour, now), hour);
        assert_eq!(backup_time("valycheck-20261213T114000Z.db"), Some(at("2026-12-13T11:40:00Z")));
        assert_eq!(backup_time("valycheck-latest.db"), None);
    }

    /// The scheduled backups in `dir`, by name.
    fn backups_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|name| is_backup(name))
            .collect();
        names.sort();
        names
    }

    /// Runs the job over `dir` holding one scheduled backup made `ago`,
    /// for at most `within` or until a new backup appears; returns the
    /// backups then in `dir`.
    async fn after_restart(ago: Duration, every: Duration, within: Duration) -> Vec<String> {
        let data = tempfile::tempdir().unwrap();
        let store = Store::open(&data.path().join(DB_FILE)).await.unwrap();
        let dir = data.path().join(DIR);
        std::fs::create_dir_all(&dir).unwrap();
        let made =
            Timestamp::now().checked_sub(jiff::SignedDuration::try_from(ago).unwrap()).unwrap();
        std::fs::write(dir.join(format!("{PREFIX}{}{SUFFIX}", made.strftime(TIME))), "old")
            .unwrap();
        let shutdown = CancellationToken::new();
        let job =
            tokio::spawn(scheduled(store.clone(), dir.clone(), every, keep(5), shutdown.clone()));
        let deadline = Instant::now().checked_add(within).unwrap();
        while backups_in(&dir).len() < 2 && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        shutdown.cancel();
        job.await.unwrap();
        store.close().await;
        backups_in(&dir)
    }

    #[tokio::test]
    async fn a_restart_backs_up_at_once_when_the_newest_backup_is_older_than_the_interval() {
        // Restarted every few seconds with a daily interval: the old process
        // never reached its first tick, but this one backs up at once.
        let day = Duration::from_hours(24);
        let backups = after_restart(Duration::from_hours(25), day, Duration::from_secs(10)).await;
        assert_eq!(backups.len(), 2, "{backups:?}");
    }

    #[tokio::test]
    async fn a_restart_does_not_back_up_early_when_the_newest_backup_is_fresh() {
        let day = Duration::from_hours(24);
        let backups = after_restart(Duration::from_mins(1), day, Duration::from_millis(500)).await;
        assert_eq!(backups.len(), 1, "{backups:?}");
    }

    #[tokio::test]
    async fn rotation_names_the_directory_it_cannot_read() {
        let data = tempfile::tempdir().unwrap();
        let missing = data.path().join(DIR);
        let err = rotate(&missing, keep(1)).await.unwrap_err();
        assert!(err.contains(&missing.display().to_string()), "{err}");
    }

    #[test]
    fn a_postgres_store_is_not_backed_up() {
        let url = "postgres://u:s3cret@db/valycheck".parse().unwrap();
        let data = tempfile::tempdir().unwrap();
        let dest = data.path().join("never-written.db");
        let err = once(&Database::Postgres(url), &dest).unwrap_err().to_string();
        assert!(err.contains("pg_dump") && !err.contains("s3cret"), "{err}");
        assert!(!dest.exists());

        let flags = ["valycheck", "--backup-interval=1d", "--database-url=postgres://db/v"];
        let settings = <Settings as clap::Parser>::try_parse_from(flags).unwrap();
        assert!(check(&settings).unwrap_err().contains("pg_dump"));
        let settings = <Settings as clap::Parser>::try_parse_from(&flags[..2]).unwrap();
        assert_eq!(check(&settings), Ok(()));
    }
}
