//! SQLite storage: migrations, repositories, retention and rollups.
//!
//! [`Store::open`] creates or opens the database file, turns on WAL and
//! foreign keys, and runs the embedded migrations. The repositories are
//! methods on [`Store`]: monitors, beats, each monitor's current health,
//! alerts and the notification log, the admin account and its TOTP second
//! factor, the maintenance windows added in the web UI, and the API tokens;
//! [`Store::sessions`] is the login session store, and [`Store::backup`]
//! writes a consistent copy of the live database.
//! The rollup and retention jobs ([`Store::roll_up`], [`Store::prune`]) and
//! the chart query ([`Store::rollups`]) are methods too; scheduling them is
//! the caller's job.
//!
//! Queries are checked at runtime (`sqlx::query`), not at compile time, so a
//! build needs neither a database nor offline query data; the repository
//! tests run every query against a migrated database instead.
#![forbid(unsafe_code)]

mod admin;
mod alerts;
mod backup;
mod beats;
mod codec;
mod error;
mod maintenance;
mod monitors;
mod rollup;
mod tokens;
mod totp;

use std::{path::Path, time::Duration};

use sqlx::{
    SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
};

pub use admin::Admin;
pub use alerts::{SendRecord, StoredAlert};
pub use error::Error;
pub use maintenance::StoredWindow;
pub use rollup::{Bucket, ChartRange, PruneReport, RollupReport};
pub use tokens::{ApiToken, NewToken, Scope, UnknownScope};
pub use totp::StoredTotp;
pub use tower_sessions_sqlx_store::SqliteStore;

/// The result of a store operation.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// How long a connection waits for another writer before giving up.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// A handle to the database: a connection pool, cheap to clone.
#[derive(Debug, Clone)]
pub struct Store {
    pool: SqlitePool,
}

impl Store {
    /// Opens the database at `path`, creating it when missing, and brings
    /// its schema up to date.
    ///
    /// # Errors
    ///
    /// When the file cannot be opened or a migration fails.
    pub async fn open(path: &Path) -> Result<Self> {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .foreign_keys(true)
            .busy_timeout(BUSY_TIMEOUT);
        let pool = SqlitePoolOptions::new().connect_with(options).await?;
        sqlx::migrate!("./migrations").run(&pool).await?;
        Ok(Self { pool })
    }

    /// Closes every connection, checkpointing the WAL.
    pub async fn close(&self) {
        self.pool.close().await;
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use tempfile::TempDir;

    use super::Store;

    /// A store on a fresh database in a temporary directory, removed when
    /// the returned guard drops.
    pub async fn fresh() -> (Store, TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("valycheck.db")).await.unwrap();
        (store, dir)
    }
}

#[cfg(test)]
mod tests {
    use sqlx::Row;

    use super::*;

    #[tokio::test]
    async fn migrations_run_on_a_fresh_database() {
        let (store, _dir) = test_support::fresh().await;
        let tables: Vec<String> = sqlx::query(
            "SELECT name FROM sqlite_schema WHERE type = 'table' \
             AND name NOT IN ('_sqlx_migrations', 'sqlite_sequence') ORDER BY name",
        )
        .fetch_all(&store.pool)
        .await
        .unwrap()
        .iter()
        .map(|row| row.get(0))
        .collect();
        assert_eq!(
            tables,
            [
                "admin",
                "admin_totp",
                "alerts",
                "api_tokens",
                "beats",
                "maintenance_windows",
                "monitor_state",
                "monitors",
                "notifications",
                "rollup_daily",
                "rollup_hourly",
                "rollup_minutely",
                "rollup_watermarks",
                "totp_recovery_codes",
                "tower_sessions"
            ]
        );
    }

    #[tokio::test]
    async fn wal_and_foreign_keys_are_on() {
        let (store, _dir) = test_support::fresh().await;
        let mode: String =
            sqlx::query_scalar("PRAGMA journal_mode").fetch_one(&store.pool).await.unwrap();
        let fks: i64 =
            sqlx::query_scalar("PRAGMA foreign_keys").fetch_one(&store.pool).await.unwrap();
        assert_eq!(mode, "wal");
        assert_eq!(fks, 1);
    }

    #[tokio::test]
    async fn reopening_is_a_no_op() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("valycheck.db");
        Store::open(&path).await.unwrap().close().await;
        Store::open(&path).await.unwrap().close().await;
    }
}
