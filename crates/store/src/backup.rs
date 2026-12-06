//! Online backups with `VACUUM INTO`.

use std::{
    ffi::OsString,
    io,
    path::{Path, PathBuf},
    process,
    sync::atomic::{AtomicU64, Ordering},
};

use tokio::fs;

use crate::{Error, Pool, Result, Store};

/// Why [`Store::backup`] refuses a Postgres store.
const NOT_POSTGRES: &str = "backups with VACUUM INTO are for the SQLite store only; \
                            back up a Postgres store with pg_dump";

/// How many names [`reserve_partial`] tries before giving up.
const PARTIAL_ATTEMPTS: u32 = 16;

impl Store {
    /// Writes a consistent copy of the database to `dest`, which must not
    /// exist yet.
    ///
    /// The copy is made with `VACUUM INTO` inside one read transaction, so
    /// writers keep going while it runs and the copy is the database as of
    /// its start. It is written beside `dest` under a name of its own
    /// ending in `.partial`, reserved by creating it exclusively, and linked
    /// into place once complete, so `dest` never holds half a backup, a file
    /// that appears at `dest` during the copy is never replaced, and two
    /// backups to one `dest` never touch each other's copy. A `.partial`
    /// file left by an interrupted run is left alone; this run's own is
    /// removed on every exit, and when that removal fails it is logged with
    /// its path.
    ///
    /// # Errors
    ///
    /// [`Error::Backup`] when `dest` exists (also when it appeared during
    /// the copy), is not valid UTF-8 (SQLite takes the name as text), or
    /// cannot be written or linked, which needs a file system with hard
    /// links; [`Error::Db`] when SQLite fails the copy;
    /// [`Error::Unsupported`] on Postgres, which is backed up with its own
    /// tools (`pg_dump`).
    pub async fn backup(&self, dest: &Path) -> Result<()> {
        let Pool::Sqlite(pool) = &self.pool else {
            return Err(Error::Unsupported(NOT_POSTGRES));
        };
        let fail = |source: io::Error| Error::Backup { path: dest.to_owned(), source };
        // Only to fail early: `put_in_place` is what keeps `dest` safe.
        if fs::try_exists(dest).await.map_err(fail)? {
            return Err(fail(io::Error::new(io::ErrorKind::AlreadyExists, "file exists")));
        }
        // `partial` owns the file from here: it is removed when `partial` is
        // dropped, on every exit below, by a panic, or by the future being
        // dropped mid-copy.
        let partial = reserve_partial(dest).await.map_err(fail)?;
        let Some(name) = partial.as_ref().to_str() else {
            return Err(fail(io::Error::new(io::ErrorKind::InvalidInput, "path is not UTF-8")));
        };
        if let Err(e) = sqlx::query("VACUUM INTO ?").bind(name).execute(pool).await {
            return Err(e.into());
        }
        partial.put_in_place(dest).await.map_err(fail)
    }
}

/// The reserved `.partial` file of a backup, from [`reserve_partial`] until
/// its copy is linked into place. Dropping it removes the file, whatever
/// drops it: a return, a `?`, a panic, or the backup's future being dropped.
#[derive(Debug, PartialEq, Eq)]
struct Partial(PathBuf);

impl AsRef<Path> for Partial {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl Partial {
    /// Links the finished copy to `dest`. Linking fails with
    /// `AlreadyExists` when `dest` exists, where a rename would replace it;
    /// then `dest` is kept and the copy removed. A `partial` that cannot be
    /// removed once `dest` is in place is left behind: the backup itself
    /// succeeded.
    async fn put_in_place(self, dest: &Path) -> io::Result<()> {
        fs::hard_link(&self.0, dest).await
    }

    /// Removes the file unless it is gone already; an error names the file.
    fn remove(&self) -> io::Result<()> {
        match std::fs::remove_file(&self.0) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(io::Error::new(
                e.kind(),
                format!("cannot remove the partial backup {}: {e}", self.0.display()),
            )),
            done => done,
        }
    }
}

impl Drop for Partial {
    fn drop(&mut self) {
        // A drop must not panic, so a failure is reported only: a full copy
        // of the database then stays beside the backup.
        if let Err(e) = self.remove() {
            tracing::warn!(error = %e, "leaving a partial backup file behind");
        }
    }
}

/// Creates a new, empty file beside `dest` for the copy, named
/// `<dest>.<pid>-<n>.partial`, owned by the [`Partial`] it returns;
/// `VACUUM INTO` accepts an empty file. The exclusive create means no other
/// backup, in this process or another, writes or deletes it.
async fn reserve_partial(dest: &Path) -> io::Result<Partial> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut last = None;
    for _ in 0..PARTIAL_ATTEMPTS {
        let tag = format!("{}-{}", process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let partial = partial_path(dest, &tag);
        match fs::OpenOptions::new().write(true).create_new(true).open(&partial).await {
            Ok(_) => return Ok(Partial(partial)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => last = Some(e),
            Err(e) => return Err(e),
        }
    }
    Err(last.unwrap_or_else(|| io::Error::other("no free .partial name")))
}

/// `dest` with `.<tag>.partial` appended to its file name.
fn partial_path(dest: &Path, tag: &str) -> PathBuf {
    let mut name = dest.file_name().map_or_else(OsString::new, ToOwned::to_owned);
    name.push(format!(".{tag}.partial"));
    dest.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use std::assert_matches;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    };
    use std::time::{Duration, Instant};

    use jiff::Timestamp;
    use valycheck_core::{
        Beat, Check, Health, Labels, Monitor, MonitorId, Outcome, Source, TcpCheck, Verdict,
    };

    use super::*;
    use crate::test_support;

    fn monitor() -> Monitor {
        Monitor::new(valycheck_core::MonitorParts {
            id: MonitorId::new("db"),
            name: "db".to_owned(),
            interval: "1m".parse().unwrap(),
            retries: 0,
            labels: Labels::new(),
            source: Source::File,
            badges: false,
            check: Check::Tcp(TcpCheck { host: "127.0.0.1".to_owned(), port: 9 }),
        })
        .unwrap()
    }

    fn beat(id: &MonitorId, n: u32) -> Beat {
        let at = Timestamp::from_second(i64::from(n).saturating_add(1_800_000_000)).unwrap();
        let outcome = Outcome { verdict: Verdict::Up, latency: None, cert_expires_at: None };
        Beat { monitor: id.clone(), at, outcome, health: Health::Up }
    }

    async fn count(store: &Store, sql: &'static str) -> i64 {
        with_pool!(store, pool => sqlx::query_scalar(sql).fetch_one(pool).await.unwrap())
    }

    /// Polls `cond` until it holds, failing after ten seconds.
    async fn until(mut cond: impl FnMut() -> bool) {
        let started = Instant::now();
        while !cond() {
            assert!(started.elapsed() < Duration::from_secs(10), "condition not met in time");
            tokio::task::yield_now().await;
        }
    }

    #[tokio::test]
    async fn a_backup_of_a_live_database_is_intact_and_holds_the_data() {
        let (store, dir) = test_support::fresh().await;
        let monitor = monitor();
        store.insert_monitor(&monitor).await.unwrap();

        // A writer appending beats for as long as the backups run.
        let stop = Arc::new(AtomicBool::new(false));
        let written = Arc::new(AtomicU32::new(0));
        let writer = tokio::spawn({
            let (store, id, stop, written) =
                (store.clone(), monitor.id.clone(), stop.clone(), written.clone());
            async move {
                let mut n = 0;
                while !stop.load(Ordering::Relaxed) {
                    store.append_beat(&beat(&id, n)).await.unwrap();
                    n = n.saturating_add(1);
                    written.store(n, Ordering::Relaxed);
                    tokio::task::yield_now().await;
                }
            }
        });
        until(|| written.load(Ordering::Relaxed) >= 20).await;
        let mut copies = Vec::new();
        for i in 0..3 {
            let dest = dir.path().join(format!("backup-{i}.db"));
            let written_before = written.load(Ordering::Relaxed);
            store.backup(&dest).await.unwrap();
            copies.push((dest, written_before));
        }
        stop.store(true, Ordering::Relaxed);
        writer.await.unwrap();
        assert!(written.load(Ordering::Relaxed) > copies[0].1, "writes went on during backups");

        for (dest, written_before) in copies {
            assert_eq!(partials(dir.path()), Vec::<String>::new());
            let copy = Store::open(&dest).await.unwrap();
            let Pool::Sqlite(pool) = &copy.pool else { panic!("not SQLite") };
            let check: String =
                sqlx::query_scalar("PRAGMA integrity_check").fetch_one(pool).await.unwrap();
            assert_eq!(check, "ok");
            assert_eq!(count(&copy, "SELECT count(*) FROM monitors").await, 1);
            assert!(count(&copy, "SELECT count(*) FROM beats").await >= i64::from(written_before));
            copy.close().await;
        }
        store.close().await;
    }

    #[tokio::test]
    async fn a_backup_never_overwrites_a_file() {
        let (store, dir) = test_support::fresh().await;
        let dest = dir.path().join("taken.db");
        std::fs::write(&dest, "keep me").unwrap();
        let err = store.backup(&dest).await.unwrap_err();
        assert_matches!(&err, Error::Backup { source, .. } if source.kind() == io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "keep me");
        store.close().await;
    }

    #[tokio::test]
    async fn a_stale_partial_file_is_left_alone() {
        let (store, dir) = test_support::fresh().await;
        let dest = dir.path().join("copy.db");
        let stale = partial_path(&dest, &format!("{}-0", std::process::id()));
        std::fs::write(&stale, "left by a crash").unwrap();
        store.backup(&dest).await.unwrap();
        assert_eq!(std::fs::read_to_string(&stale).unwrap(), "left by a crash");
        let copy = Store::open(&dest).await.unwrap();
        assert_eq!(count(&copy, "SELECT count(*) FROM monitors").await, 0);
        copy.close().await;
        store.close().await;
    }

    #[tokio::test]
    async fn a_file_that_appears_at_dest_during_the_copy_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("taken.db");
        let partial = reserve_partial(&dest).await.unwrap();
        std::fs::write(&partial, "the copy").unwrap();
        // Created after `backup` checked `dest`, before the copy is put in place.
        std::fs::write(&dest, "keep me").unwrap();
        let err = Partial::put_in_place(partial, &dest).await.unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "keep me");
        assert_eq!(partials(dir.path()), Vec::<String>::new());
    }

    #[tokio::test]
    async fn a_backup_dropped_mid_copy_leaves_no_partial_file() {
        let (store, dir) = test_support::fresh().await;
        let dest = dir.path().join("copy.db");
        let mut backup = Box::pin(store.backup(&dest));
        // Polls the backup by hand, once per turn, until its `.partial` file
        // is reserved, then drops the future with the copy under way.
        tokio::time::timeout(
            Duration::from_secs(10),
            std::future::poll_fn(|cx| {
                cx.waker().wake_by_ref();
                let polled = std::future::Future::poll(backup.as_mut(), cx).is_pending();
                assert!(polled, "the backup finished before it was dropped");
                std::task::Poll::Ready(partials(dir.path()).len() == 1)
            }),
        )
        .await
        .unwrap();
        drop(backup);
        assert_eq!(partials(dir.path()), Vec::<String>::new());
    }

    #[test]
    fn a_partial_that_cannot_be_removed_is_named() {
        let dir = tempfile::tempdir().unwrap();
        // A directory cannot be removed as a file.
        let stubborn = partial_path(&dir.path().join("copy.db"), "7-0");
        std::fs::create_dir(&stubborn).unwrap();
        let err = Partial(stubborn.clone()).remove().unwrap_err();
        let shown = err.to_string();
        assert!(shown.contains(&stubborn.display().to_string()), "{shown}");
        // Dropping it reports the failure too, and does not panic.
        drop(Partial(stubborn));
    }

    #[tokio::test]
    async fn concurrent_backups_to_one_dest_leave_one_intact_copy() {
        let (store, dir) = test_support::fresh().await;
        store.insert_monitor(&monitor()).await.unwrap();
        let dest = dir.path().join("copy.db");
        let (a, b) = tokio::join!(store.backup(&dest), store.backup(&dest));
        // One backup wins, the other is refused.
        assert_matches!(
            (&a, &b),
            (Ok(()), Err(Error::Backup { source, .. })) | (Err(Error::Backup { source, .. }), Ok(()))
                if source.kind() == io::ErrorKind::AlreadyExists
        );
        assert_eq!(partials(dir.path()), Vec::<String>::new());
        let copy = Store::open(&dest).await.unwrap();
        assert_eq!(count(&copy, "SELECT count(*) FROM monitors").await, 1);
        copy.close().await;
        store.close().await;
    }

    #[test]
    fn a_partial_name_is_dest_then_its_tag() {
        let dest = Path::new("/backups/valycheck.db");
        assert_eq!(partial_path(dest, "7-1"), Path::new("/backups/valycheck.db.7-1.partial"));
    }

    #[tokio::test]
    async fn reserved_partials_never_collide() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("copy.db");
        let first = reserve_partial(&dest).await.unwrap();
        let second = reserve_partial(&dest).await.unwrap();
        assert_ne!(first, second);
        assert_eq!(partials(dir.path()).len(), 2);
    }

    /// The `.partial` files in `dir`.
    fn partials(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.ends_with(".partial"))
            .collect();
        names.sort_unstable();
        names
    }
}
