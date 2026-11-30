//! Online backups with `VACUUM INTO`.

use std::{
    ffi::OsString,
    io,
    path::{Path, PathBuf},
};

use crate::{Error, Pool, Result, Store};

/// Why [`Store::backup`] refuses a Postgres store.
const NOT_POSTGRES: &str = "backups with VACUUM INTO are for the SQLite store only; \
                            back up a Postgres store with pg_dump";

impl Store {
    /// Writes a consistent copy of the database to `dest`, which must not
    /// exist yet.
    ///
    /// The copy is made with `VACUUM INTO` inside one read transaction, so
    /// writers keep going while it runs and the copy is the database as of
    /// its start. It is written beside `dest` under a `.partial` name and
    /// renamed into place once complete, so `dest` never holds half a
    /// backup. A stale `.partial` file from an interrupted run is replaced.
    ///
    /// # Errors
    ///
    /// [`Error::Backup`] when `dest` exists, is not valid UTF-8 (SQLite
    /// takes the name as text), or cannot be written or renamed;
    /// [`Error::Db`] when SQLite fails the copy; [`Error::Unsupported`] on
    /// Postgres, which is backed up with its own tools (`pg_dump`).
    pub async fn backup(&self, dest: &Path) -> Result<()> {
        let Pool::Sqlite(pool) = &self.pool else {
            return Err(Error::Unsupported(NOT_POSTGRES));
        };
        let fail = |source: io::Error| Error::Backup { path: dest.to_owned(), source };
        if dest.try_exists().map_err(fail)? {
            return Err(fail(io::Error::new(io::ErrorKind::AlreadyExists, "file exists")));
        }
        let partial = partial_path(dest);
        let Some(name) = partial.to_str() else {
            return Err(fail(io::Error::new(io::ErrorKind::InvalidInput, "path is not UTF-8")));
        };
        match std::fs::remove_file(&partial) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(fail(e)),
        }
        if let Err(e) = sqlx::query("VACUUM INTO ?").bind(name).execute(pool).await {
            let _ = std::fs::remove_file(&partial);
            return Err(e.into());
        }
        std::fs::rename(&partial, dest).map_err(|e| {
            let _ = std::fs::remove_file(&partial);
            fail(e)
        })
    }
}

/// `dest` with `.partial` appended to its file name.
fn partial_path(dest: &Path) -> PathBuf {
    let mut name = dest.file_name().map_or_else(OsString::new, ToOwned::to_owned);
    name.push(".partial");
    dest.with_file_name(name)
}

#[cfg(test)]
mod tests {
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
        Monitor {
            id: MonitorId::new("db"),
            name: "db".to_owned(),
            interval: "1m".parse().unwrap(),
            retries: 0,
            labels: Labels::new(),
            source: Source::File,
            badges: false,
            check: Check::Tcp(TcpCheck { host: "127.0.0.1".to_owned(), port: 9 }),
        }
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
            assert!(!partial_path(&dest).exists());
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
        assert!(
            matches!(&err, Error::Backup { source, .. } if source.kind() == io::ErrorKind::AlreadyExists),
            "{err}"
        );
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "keep me");
        store.close().await;
    }

    #[tokio::test]
    async fn a_stale_partial_file_is_replaced() {
        let (store, dir) = test_support::fresh().await;
        let dest = dir.path().join("copy.db");
        std::fs::write(partial_path(&dest), "left by a crash").unwrap();
        store.backup(&dest).await.unwrap();
        assert!(!partial_path(&dest).exists());
        let copy = Store::open(&dest).await.unwrap();
        assert_eq!(count(&copy, "SELECT count(*) FROM monitors").await, 0);
        copy.close().await;
        store.close().await;
    }
}
