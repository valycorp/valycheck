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
    fmt, io,
    num::NonZero,
    path::{Path, PathBuf},
    str::FromStr,
    time::Duration,
};

use jiff::Timestamp;
use tokio::time::MissedTickBehavior;
use tokio_util::sync::CancellationToken;
use valycheck_store::{Database, Store};

use crate::config::{Retention, Settings};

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

/// The scheduled backup settings.
#[derive(Debug, Clone, PartialEq, Eq, clap::Args)]
pub struct BackupSettings {
    /// How often to back up into `<data_dir>/backups`, such as `1d` or
    /// `6h` (at least `1m`); no scheduled backups without it.
    #[arg(long, env = "VALYCHECK_BACKUP_INTERVAL")]
    pub backup_interval: Option<Every>,
    /// How many scheduled backups to keep; older ones are deleted.
    #[arg(long, env = "VALYCHECK_BACKUP_KEEP", default_value = "7")]
    pub backup_keep: NonZero<usize>,
}

/// How often scheduled backups run: a duration of at least a minute, so
/// two backups never share a file name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Every(Retention);

impl Every {
    /// The shortest interval.
    const MIN: Duration = Duration::from_mins(1);

    /// The length of time as a [`Duration`].
    pub const fn as_duration(&self) -> Duration {
        self.0.as_duration()
    }
}

impl FromStr for Every {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let every = Self(s.parse()?);
        if every.as_duration() < Self::MIN {
            return Err(format!("{s:?} is too short; back up at most once a minute"));
        }
        Ok(every)
    }
}

impl fmt::Display for Every {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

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
    let store = crate::app::open_existing_sqlite(db).await?;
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

/// Backs up into `dir` every `every`, first one `every` from now, keeping
/// the newest `keep`, until `shutdown`. A backup cut short by shutdown
/// leaves only a `.partial` file, which the next run deletes.
async fn scheduled(
    store: Store,
    dir: PathBuf,
    every: Duration,
    keep: NonZero<usize>,
    shutdown: CancellationToken,
) {
    let mut ticks = tokio::time::interval(every);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    ticks.tick().await; // the first tick is now: skip it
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
    name.strip_prefix(PREFIX)
        .and_then(|rest| rest.strip_suffix(SUFFIX))
        .is_some_and(|time| jiff::fmt::strtime::parse(TIME, time).is_ok())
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
    use crate::app;

    fn sqlite(data: &tempfile::TempDir) -> Database {
        Database::Sqlite(data.path().join(app::DB_FILE))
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

    #[test]
    fn the_backup_count_is_parsed_and_zero_is_refused() {
        let parse = |flag: &str| <Settings as clap::Parser>::try_parse_from(["valycheck", flag]);
        assert_eq!(parse("--backup-keep=3").unwrap().backup.backup_keep, keep(3));
        assert!(parse("--backup-keep=0").is_err());
    }

    #[test]
    fn the_interval_is_at_least_a_minute() {
        assert_eq!("1m".parse::<Every>().unwrap().as_duration(), Duration::from_mins(1));
        assert_eq!("1d".parse::<Every>().unwrap().to_string(), "1d");
        for bad in ["59s", "0s", "-1h", "often"] {
            assert!(bad.parse::<Every>().is_err(), "{bad}");
        }
    }

    #[tokio::test]
    async fn scheduled_runs_keep_the_newest_n() {
        let data = tempfile::tempdir().unwrap();
        let store = Store::open(&data.path().join(app::DB_FILE)).await.unwrap();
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
        assert!(!data.path().join(app::DB_FILE).exists());
        assert!(!dest.exists());
    }

    #[test]
    fn backing_up_copies_the_data_dir_database() {
        let data = tempfile::tempdir().unwrap();
        let dest = data.path().join("copy.db");
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let store = Store::open(&data.path().join(app::DB_FILE)).await.unwrap();
            store.close().await;
        });
        once(&sqlite(&data), &dest).unwrap();
        assert!(dest.exists());
        assert!(once(&sqlite(&data), &dest).is_err(), "an existing file is not overwritten");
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
