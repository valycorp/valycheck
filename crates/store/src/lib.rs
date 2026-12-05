//! Storage on SQLite (the default) or Postgres: migrations, repositories,
//! retention and rollups.
//!
//! [`Store::open`] creates or opens a SQLite database file, turns on WAL and
//! foreign keys, and runs the embedded migrations; [`Store::connect`] opens
//! the [`Database`] the settings name, which may be a Postgres database
//! instead, migrated from its own copy of the migrations. The repositories are
//! methods on [`Store`]: monitors, beats, each monitor's current health,
//! alerts and the notification log, the admin account and its TOTP second
//! factor, the maintenance windows added in the web UI, and the API tokens;
//! [`Store::sessions`] is the login session store, and [`Store::backup`]
//! writes a consistent copy of a live SQLite database.
//! The rollup and retention jobs ([`Store::roll_up`], [`Store::prune`]) and
//! the chart query ([`Store::rollups`]) are methods too; scheduling them is
//! the caller's job.
//!
//! Queries are checked at runtime (`sqlx::query`), not at compile time, so a
//! build needs neither a database nor offline query data; the repository
//! tests run every query against a migrated database of each backend instead.
//! Both backends run the same SQL: it is written once, in the dialect both
//! speak, with `$1`-style parameters, which both drivers bind by number.
//! The private `with_pool!` macro compiles a method's body once per driver. Only the schema,
//! the rollup jobs' locking, the session table and backups differ, and the
//! code says where.
#![forbid(unsafe_code)]

/// Evaluates `$body` with `$pool` bound to `$store`'s pool, compiled once
/// per backend: sqlx has no pool type both drivers share, so the same code
/// is type-checked against each.
macro_rules! with_pool {
    ($store:expr, $pool:ident => $body:expr) => {
        match &$store.pool {
            $crate::Pool::Sqlite($pool) => $body,
            $crate::Pool::Postgres($pool) => $body,
        }
    };
}

/// Defines store test cases that run on every backend. Each
/// `async fn name(db) { ... }` becomes a case taking a [`test_support::TestDb`],
/// a `#[tokio::test]` running it on SQLite (in a `sqlite` module), and an
/// entry of the module's `SUITE`, which the crate's Postgres test runs.
#[cfg(test)]
macro_rules! store_tests {
    ($( $(#[$attr:meta])* async fn $name:ident($db:ident) $body:block )+) => {
        $(
            $(#[$attr])*
            async fn $name($db: &$crate::test_support::TestDb) $body
        )+

        mod sqlite {
            $(
                #[tokio::test]
                async fn $name() {
                    super::$name(&$crate::test_support::TestDb::sqlite()).await;
                }
            )+
        }

        pub(crate) const SUITE: &[(&str, $crate::test_support::Case)] =
            &[$( (stringify!($name), |db| Box::pin($name(db))) ),+];
    };
}

mod admin;
mod alerts;
mod backup;
mod beats;
mod codec;
mod database;
mod error;
mod maintenance;
mod monitors;
mod rollup;
mod sessions;
#[cfg(test)]
mod test_support;
mod tokens;
mod totp;

use std::{path::Path, time::Duration};

use sqlx::{
    PgPool, SqlitePool,
    postgres::PgPoolOptions,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
};

pub use admin::Admin;
pub use alerts::{SendRecord, StoredAlert};
pub use database::{Database, PostgresUrl, PostgresUrlError};
pub use error::{CorruptRow, Error};
pub use maintenance::StoredWindow;
pub use rollup::{Bucket, ChartRange, PruneReport, RollupReport};
pub use sessions::Sessions;
pub use tokens::{ApiToken, NewToken, Scope, UnknownScope};
pub use totp::{StoredTotp, TotpKey};

/// The result of a store operation.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// How long a connection waits for another writer before giving up.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// How long a Postgres statement waits for a lock (a row's, or the rollup
/// jobs' advisory lock) before it fails: the Postgres counterpart of
/// [`BUSY_TIMEOUT`]. Set as the session's `lock_timeout`.
const LOCK_TIMEOUT: Duration = BUSY_TIMEOUT;

/// How long a Postgres statement may run before the server cancels it, so a
/// stalled server or query fails the call instead of hanging it. Set as the
/// session's `statement_timeout`; generous, as a rollup or prune over a
/// large table is one statement.
const STATEMENT_TIMEOUT: Duration = Duration::from_mins(2);

/// A handle to the database: a connection pool, cheap to clone.
#[derive(Debug, Clone)]
pub struct Store {
    pool: Pool,
}

/// The connection pool of the backend in use.
#[derive(Debug, Clone)]
enum Pool {
    Sqlite(SqlitePool),
    Postgres(PgPool),
}

impl Store {
    /// Opens `database`, creating a missing SQLite file (a Postgres database
    /// must exist), and brings its schema up to date.
    ///
    /// # Errors
    ///
    /// When the database cannot be opened or reached, or a migration or the
    /// rewrite of legacy JSON pointers fails.
    pub async fn connect(database: &Database) -> Result<Self> {
        match database {
            Database::Sqlite(path) => Self::open(path).await,
            Database::Postgres(url) => {
                let options = url.options()?;
                tracing::info!(database = %url, tls = ?options.get_ssl_mode(), "connecting to Postgres");
                let pool = PgPoolOptions::new().connect_with(options).await?;
                sqlx::migrate!("./migrations-postgres").run(&pool).await?;
                Self::ready(Pool::Postgres(pool)).await
            }
        }
    }

    /// Opens the SQLite database at `path`, creating it when missing, and
    /// brings its schema up to date.
    ///
    /// # Errors
    ///
    /// When the file cannot be opened, or a migration or the rewrite of legacy
    /// JSON pointers fails.
    pub async fn open(path: &Path) -> Result<Self> {
        Self::open_sqlite(path, true).await
    }

    /// Opens the SQLite database at `path`, which must exist already, and
    /// brings its schema up to date. Unlike [`Store::open`] it never creates
    /// the file, so a database that is missing when it is opened is an error
    /// rather than a new empty one.
    ///
    /// # Errors
    ///
    /// When the file is missing or cannot be opened, or a migration or the
    /// rewrite of legacy JSON pointers fails.
    pub async fn open_existing(path: &Path) -> Result<Self> {
        Self::open_sqlite(path, false).await
    }

    /// Opens the SQLite database at `path`, creating it when missing only
    /// when `create`, and brings its schema up to date.
    async fn open_sqlite(path: &Path, create: bool) -> Result<Self> {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(create)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .foreign_keys(true)
            .busy_timeout(BUSY_TIMEOUT);
        let pool = SqlitePoolOptions::new().connect_with(options).await?;
        sqlx::migrate!("./migrations").run(&pool).await?;
        Self::ready(Pool::Sqlite(pool)).await
    }

    /// The store on `pool`, whose schema is up to date, once the data fixes
    /// SQL migrations cannot express have run: the JSON pointers stored
    /// before they were validated are rewritten.
    async fn ready(pool: Pool) -> Result<Self> {
        let store = Self { pool };
        let rewritten = store.rewrite_legacy_pointers().await?;
        if rewritten > 0 {
            tracing::info!(
                monitors = rewritten,
                "rewrote stored JSON pointer assertions saved before pointers were validated"
            );
        }
        Ok(store)
    }

    /// Closes every connection, checkpointing a SQLite WAL.
    pub async fn close(&self) {
        with_pool!(self, pool => pool.close().await);
    }
}

#[cfg(test)]
mod tests {
    use std::assert_matches;

    use sqlx::Row;

    use super::*;
    use crate::test_support::{TestDb, fresh};

    /// Every case of the store suite, by module.
    fn suite() -> impl Iterator<Item = &'static (&'static str, test_support::Case)> {
        [
            SUITE,
            admin::tests::SUITE,
            alerts::tests::SUITE,
            beats::tests::SUITE,
            maintenance::tests::SUITE,
            monitors::tests::SUITE,
            rollup::tests::SUITE,
            tokens::tests::SUITE,
            totp::tests::SUITE,
        ]
        .into_iter()
        .flatten()
    }

    #[tokio::test]
    #[ignore = "starts a Postgres container: needs Docker (ops qa runs it)"]
    async fn the_store_suite_passes_on_postgres() {
        let Some(db) = TestDb::postgres().await else { return };
        for (name, case) in suite() {
            eprintln!("postgres: {name}");
            case(&db).await;
        }
        rollup::tests::a_run_blocked_on_the_lock_gives_up(&db).await;
        let store = db.fresh().await;
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("backup.db");
        let err = store.backup(&dest).await.unwrap_err();
        assert_matches!(err, Error::Unsupported(_));
        assert!(err.to_string().contains("pg_dump"), "{err}");
        assert!(!dest.exists());
        store.close().await;
    }

    #[test]
    fn both_backends_have_the_same_migrations() {
        let versions = |migrator: sqlx::migrate::Migrator| -> Vec<(i64, String)> {
            migrator.iter().map(|m| (m.version, m.description.to_string())).collect()
        };
        assert_eq!(
            versions(sqlx::migrate!("./migrations")),
            versions(sqlx::migrate!("./migrations-postgres")),
            "every migration needs a Postgres port in migrations-postgres/, under the same name"
        );
    }

    const TABLES: [&str; 14] = [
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
    ];

    store_tests! {
        async fn migrations_run_on_a_fresh_database(db) {
            let store = db.fresh().await;
            let (tables, sessions): (Vec<String>, &str) = match &store.pool {
                Pool::Sqlite(pool) => (
                    sqlx::query(
                        "SELECT name FROM sqlite_schema WHERE type = 'table' \
                         AND name NOT IN ('_sqlx_migrations', 'sqlite_sequence', 'tower_sessions') \
                         ORDER BY name",
                    )
                    .fetch_all(pool)
                    .await
                    .unwrap()
                    .iter()
                    .map(|row| row.get(0))
                    .collect(),
                    "SELECT count(*) FROM tower_sessions",
                ),
                Pool::Postgres(pool) => (
                    sqlx::query(
                        "SELECT table_name::text FROM information_schema.tables \
                         WHERE table_schema = current_schema() AND table_name <> '_sqlx_migrations' \
                         ORDER BY table_name",
                    )
                    .fetch_all(pool)
                    .await
                    .unwrap()
                    .iter()
                    .map(|row| row.get(0))
                    .collect(),
                    "SELECT count(*) FROM tower_sessions.session",
                ),
            };
            assert_eq!(tables, TABLES);
            let none: i64 = with_pool!(store, pool => {
                sqlx::query_scalar(sessions).fetch_one(pool).await.unwrap()
            });
            assert_eq!(none, 0);
            store.close().await;
        }

        async fn reopening_is_a_no_op(db) {
            db.fresh().await.close().await;
            db.reopen().await.close().await;
            db.reopen().await.close().await;
        }
    }

    #[tokio::test]
    async fn wal_and_foreign_keys_are_on() {
        let (store, _dir) = fresh().await;
        let Pool::Sqlite(pool) = &store.pool else { panic!("not SQLite") };
        let mode: String = sqlx::query_scalar("PRAGMA journal_mode").fetch_one(pool).await.unwrap();
        let fks: i64 = sqlx::query_scalar("PRAGMA foreign_keys").fetch_one(pool).await.unwrap();
        assert_eq!(mode, "wal");
        assert_eq!(fks, 1);
    }
}
