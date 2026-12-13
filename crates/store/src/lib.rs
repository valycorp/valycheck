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

use std::{future::Future, io, path::Path, time::Duration};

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
pub use monitors::UnloadableMonitor;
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
/// slow query, or one stuck behind a server that is alive but stalled, fails
/// the call instead of hanging it. Set as the session's `statement_timeout`;
/// generous, as a rollup or prune over a large table is one statement.
///
/// The server enforces it, and has to send the cancellation back, so it
/// cannot help when the server cannot be heard at all (a dropped route, an
/// expired firewall or NAT entry, a host powered off): that is what the
/// client-side [`ANSWER_WITHIN`] covers.
const STATEMENT_TIMEOUT: Duration = Duration::from_mins(2);

/// How long a Postgres store call, or one statement of the rollup and
/// retention jobs, waits for the database before failing with
/// [`Error::NoAnswer`]: [`STATEMENT_TIMEOUT`] and a minute more, for the
/// pool's connection wait (30 s at most) and the round trips around the
/// statement. Enforced by the client, so it holds when the connection goes
/// silent; the connection is then closed rather than reused. SQLite calls,
/// on a local file with its own [`BUSY_TIMEOUT`], are not bounded this way;
/// the migrations [`Store::connect`] runs have a bound of their own,
/// [`MIGRATE_WITHIN`].
const ANSWER_WITHIN: Duration = STATEMENT_TIMEOUT.saturating_add(Duration::from_mins(1));

/// How long the Postgres migrations [`Store::connect`] runs may take, all
/// together, before the start fails with [`Error::NoAnswer`]: without it, a
/// connection that goes silent mid-migration hangs the start, with nothing
/// logged, for as long as the kernel keeps the socket. Enforced by the
/// client, like [`ANSWER_WITHIN`], and far above it, as one migration may
/// rewrite a large table. A start that fails here is restarted by its
/// supervisor; a migration cut short is rolled back with its transaction.
const MIGRATE_WITHIN: Duration = Duration::from_mins(30);

/// A handle to the database: a connection pool, cheap to clone.
#[derive(Debug, Clone)]
pub struct Store {
    pool: Pool,
    /// How long a Postgres call may wait for an answer: [`ANSWER_WITHIN`],
    /// shorter in tests.
    answer_within: Duration,
}

/// `call`, or [`Error::NoAnswer`] when it has not finished after `bound`.
/// Dropping a call cut short drops its connection mid-query, which the
/// pool's release ping then closes.
async fn within<T, E: Into<Error>>(
    bound: Duration,
    call: impl Future<Output = Result<T, E>>,
) -> Result<T> {
    match tokio::time::timeout(bound, call).await {
        Ok(done) => done.map_err(Into::into),
        Err(_) => Err(Error::NoAnswer { within: bound }),
    }
}

/// Brings the Postgres schema on `pool` up to date, failing with
/// [`Error::NoAnswer`] when the migrations have not finished after `bound`.
async fn migrate_postgres(pool: &PgPool, bound: Duration) -> Result<()> {
    within(bound, sqlx::migrate!("./migrations-postgres").run(pool)).await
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
    /// rewrite of legacy JSON pointers fails. On Postgres, migrations that
    /// have not finished after 30 minutes fail with [`Error::NoAnswer`].
    pub async fn connect(database: &Database) -> Result<Self> {
        match database {
            Database::Sqlite(path) => Self::open(path).await,
            Database::Postgres(url) => Self::connect_postgres(url, ANSWER_WITHIN).await,
        }
    }

    /// Opens the Postgres database at `url`, whose calls wait at most
    /// `answer_within` for an answer, and brings its schema up to date.
    async fn connect_postgres(url: &PostgresUrl, answer_within: Duration) -> Result<Self> {
        let options = url.options()?;
        tracing::info!(database = %url, tls = ?options.get_ssl_mode(), "connecting to Postgres");
        // sqlx pings a connection before taking it back, with no deadline,
        // so one left silent by a call that timed out would hang there for
        // good, holding its slot. Pinging first, within the bound, closes
        // it instead.
        let pool = PgPoolOptions::new()
            .after_release(move |conn, _| {
                Box::pin(async move {
                    match tokio::time::timeout(answer_within, sqlx::Connection::ping(conn)).await {
                        Ok(pinged) => pinged.map(|()| true),
                        Err(_) => Err(sqlx::Error::Io(io::Error::new(
                            io::ErrorKind::TimedOut,
                            "the connection did not answer a ping on release",
                        ))),
                    }
                })
            })
            .connect_with(options)
            .await?;
        migrate_postgres(&pool, MIGRATE_WITHIN).await?;
        Self::ready(Pool::Postgres(pool), answer_within).await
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
        Self::ready(Pool::Sqlite(pool), ANSWER_WITHIN).await
    }

    /// The store on `pool`, whose schema is up to date, once the data fixes
    /// SQL migrations cannot express have run: the JSON pointers stored
    /// before they were validated are rewritten.
    async fn ready(pool: Pool, answer_within: Duration) -> Result<Self> {
        let store = Self { pool, answer_within };
        let rewritten = store.rewrite_legacy_pointers().await?;
        if rewritten > 0 {
            tracing::info!(
                monitors = rewritten,
                "rewrote stored JSON pointer assertions saved before pointers were validated"
            );
        }
        Ok(store)
    }

    /// `call`, failing with [`Error::NoAnswer`] when it runs on Postgres
    /// and has no answer within [`ANSWER_WITHIN`]. Every store method that
    /// queries wraps its body in it.
    ///
    /// `call` is boxed before the returned future is built: a body holding
    /// a sqlx pool's `begin()` is about 25 KB, and stored inline it would
    /// make every store method's future, and each of its callers', as large.
    fn bounded<T>(&self, call: impl Future<Output = Result<T>>) -> impl Future<Output = Result<T>> {
        let call = Box::pin(call);
        async move {
            match self.pool {
                Pool::Sqlite(_) => call.await,
                Pool::Postgres(_) => within(self.answer_within, call).await,
            }
        }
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

    use jiff::Timestamp;

    use super::*;
    use crate::test_support::{TestDb, assert_check_refuses, blob, execute, fresh};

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
        a_call_on_a_silent_connection_fails_within_the_bound(&db).await;
        migrations_on_a_silent_connection_fail_within_their_bound(&db).await;
        let store = db.fresh().await;
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("backup.db");
        let err = store.backup(&dest).await.unwrap_err();
        assert_matches!(err, Error::Unsupported(_));
        assert!(err.to_string().contains("pg_dump"), "{err}");
        assert!(!dest.exists());
        store.close().await;
    }

    /// A Postgres call whose connection goes silent fails with
    /// [`Error::NoAnswer`] once its bound is up, instead of hanging, and its
    /// connection is closed rather than handed back to the pool. Run by the
    /// crate's Postgres test.
    async fn a_call_on_a_silent_connection_fails_within_the_bound(db: &TestDb) {
        const BOUND: Duration = Duration::from_secs(1);
        let (url, silent) = db.fresh_behind_proxy().await.expect("a Postgres TestDb");
        let store = Store::connect_postgres(&url, BOUND).await.unwrap();
        let Pool::Postgres(pool) = &store.pool else { panic!("not Postgres") };
        assert_eq!(store.monitors().await.unwrap(), []);
        let connections = pool.size();

        silent.store(true, std::sync::atomic::Ordering::SeqCst);
        let started = std::time::Instant::now();
        let err = store.monitors().await.unwrap_err();
        let waited = started.elapsed();
        assert!((BOUND..BOUND.saturating_mul(5)).contains(&waited), "{waited:?}");
        assert_matches!(err, Error::NoAnswer { within: BOUND });
        assert_eq!(err.to_string(), "the database did not answer within 1s");

        // Its release ping goes unanswered too, so the pool closes it.
        let deadline = std::time::Instant::now().checked_add(BOUND.saturating_mul(10)).unwrap();
        while pool.size() >= connections {
            assert!(std::time::Instant::now() < deadline, "the silent connection is still pooled");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// Postgres migrations whose connection goes silent fail with
    /// [`Error::NoAnswer`] once their bound is up, instead of hanging the
    /// start. Run by the crate's Postgres test.
    async fn migrations_on_a_silent_connection_fail_within_their_bound(db: &TestDb) {
        const BOUND: Duration = Duration::from_secs(1);
        let (url, silent) = db.fresh_behind_proxy().await.expect("a Postgres TestDb");
        let pool = PgPoolOptions::new().connect_with(url.options().unwrap()).await.unwrap();

        silent.store(true, std::sync::atomic::Ordering::SeqCst);
        let started = std::time::Instant::now();
        let err = migrate_postgres(&pool, BOUND).await.unwrap_err();
        let waited = started.elapsed();
        assert!((BOUND..BOUND.saturating_mul(5)).contains(&waited), "{waited:?}");
        assert_matches!(err, Error::NoAnswer { within: BOUND });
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

    /// A table's columns, a row its checks accept, and rows that each break
    /// one check by differing from it in one value.
    type CheckCase = (&'static str, String, Vec<String>);

    /// The [`CheckCase`]s of the auth tables, in an order each accepted row
    /// can be written in.
    fn auth_check_cases(store: &Store) -> [CheckCase; 3] {
        let (key, short_key) = (blob(store, &[7; 16]), blob(store, &[7; 15]));
        let argon = "'$argon2id$v=19$x'";
        [
            (
                "admin (id, username, password_hash)",
                format!("1, 'a', {argon}"),
                vec![
                    format!("2, 'a', {argon}"),
                    format!("1, '  ', {argon}"),
                    "1, 'a', '$2b$12$x'".into(),
                    "1, 'a', '$ARGON2ID$v=19$x'".into(),
                ],
            ),
            (
                "admin_totp (id, secret, last_step)",
                format!("1, {key}, 0"),
                vec![format!("2, {key}, 0"), format!("1, {short_key}, 0"), format!("1, {key}, -1")],
            ),
            (
                "totp_recovery_codes (hash)",
                format!("'{}'", "0".repeat(64)),
                vec![format!("'{}'", "0".repeat(63)), format!("'{}'", "0".repeat(65))],
            ),
        ]
    }

    /// The [`CheckCase`]s of the other tables the store also checks in Rust
    /// or writes JSON to; the alerts need a monitor `m`.
    fn check_cases() -> [CheckCase; 4] {
        let hash = "0".repeat(64);
        [
            (
                "alerts (monitor_id, fingerprint, labels, annotations, started_at, ended_at)",
                "'m', 1, '{}', '{}', 2, 3".into(),
                vec![
                    "'m', 1, '[]', '{}', 2, 3".into(),
                    "'m', 1, '{}', '[]', 2, 3".into(),
                    "'m', 1, '{}', '{}', 2, 1".into(),
                ],
            ),
            (
                "notifications (receiver, group_key, at, firing, resolved)",
                "'r', 'g', 1, '[]', '[]'".into(),
                vec!["'r', 'g', 1, '{}', '[]'".into(), "'r', 'g', 1, '[]', '{}'".into()],
            ),
            (
                "maintenance_windows (name, matchers, starts_at, ends_at)",
                "'w', '[]', 1, 2".into(),
                vec!["'', '[]', 1, 2".into(), "'w', '{}', 1, 2".into(), "'w', '[]', 1, 1".into()],
            ),
            (
                "api_tokens (name, hash, scopes, created_at)",
                format!("'t', '{hash}', '[]', 1"),
                vec![
                    format!("'  ', '{hash}', '[]', 1"),
                    format!("'t', '{}', '[]', 1", "0".repeat(63)),
                    format!("'t', '{}', '[]', 1", "A".repeat(64)),
                    format!("'t', '{}', '[]', 1", "g".repeat(64)),
                    format!("'t', '{hash}', '{{}}', 1"),
                ],
            ),
        ]
    }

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

        async fn the_schema_refuses_rows_that_break_its_checks(db) {
            let store = db.fresh().await;
            let monitor = "monitors (id, name, interval, retries, labels, source, check_json) \
                           VALUES ('m', 'm', '1m', 0, '{}', 'file', '{}')";
            execute(&store, &format!("INSERT INTO {monitor}")).await.unwrap();
            for (into, valid, broken) in auth_check_cases(&store).into_iter().chain(check_cases()) {
                for values in broken {
                    let sql = format!("INSERT INTO {into} VALUES ({values})");
                    assert_check_refuses(&store, &sql).await;
                }
                let valid = format!("INSERT INTO {into} VALUES ({valid})");
                execute(&store, &valid).await.unwrap_or_else(|e| panic!("{valid}: {e}"));
            }
            store.close().await;
        }

        async fn the_store_and_the_schema_agree_a_window_name_of_spaces_is_not_blank(db) {
            let store = db.fresh().await;
            let window = |name: &str| StoredWindow {
                name: name.to_owned(),
                matchers: Vec::new(),
                starts_at: Timestamp::from_second(1).unwrap(),
                ends_at: Timestamp::from_second(2).unwrap(),
            };
            let sql = |name: &str| {
                format!(
                    "INSERT INTO maintenance_windows (name, matchers, starts_at, ends_at) \
                     VALUES ('{name}', '[]', 1, 2)"
                )
            };
            store.insert_window(&window("   ")).await.unwrap();
            execute(&store, &sql("   ")).await.unwrap();
            assert_matches!(
                store.insert_window(&window("")).await,
                Err(Error::Invalid { what: "window name", .. })
            );
            assert_check_refuses(&store, &sql("")).await;
            store.close().await;
        }

        async fn the_store_and_the_schema_agree_on_a_blank_token_name_and_its_hash(db) {
            let store = db.fresh().await;
            let token = |name: &str, hash: String| NewToken {
                name: name.to_owned(),
                hash,
                scopes: vec![Scope::Read],
                created_at: Timestamp::from_second(1).unwrap(),
            };
            let sql = |name: &str, hash: String| {
                format!(
                    "INSERT INTO api_tokens (name, hash, scopes, created_at) \
                     VALUES ('{name}', '{hash}', '[\"read\"]', 1)"
                )
            };
            let hash = |n: u8| format!("{n:064x}");
            // Spaces alone are blank to both; something between them is not.
            assert_matches!(
                store.insert_token(&token("   ", hash(1))).await,
                Err(Error::Invalid { what: "token name", .. })
            );
            assert_check_refuses(&store, &sql("   ", hash(1))).await;
            store.insert_token(&token(" x ", hash(1))).await.unwrap();
            execute(&store, &sql(" x ", hash(2))).await.unwrap();
            // The hash is lowercase hex to both.
            let upper = "AB".repeat(32);
            assert_matches!(
                store.insert_token(&token("t", upper.clone())).await,
                Err(Error::Invalid { what: "token hash", .. })
            );
            assert_check_refuses(&store, &sql("t", upper)).await;
            store.close().await;
        }

        async fn the_store_and_the_schema_agree_an_uppercase_argon2id_prefix_is_not_argon2id(db) {
            let store = db.fresh().await;
            let upper = "$ARGON2ID$v=19$m=8,t=1,p=1$c2FsdHNhbHQ$aGFzaA";
            let admin = Admin { username: "root".to_owned(), password_hash: upper.to_owned() };
            assert_matches!(
                store.create_admin(&admin).await,
                Err(Error::Invalid { what: "admin password hash", .. })
            );
            let sql = format!(
                "INSERT INTO admin (id, username, password_hash) VALUES (1, 'root', '{upper}')"
            );
            assert_check_refuses(&store, &sql).await;
            assert_eq!(store.admin().await.unwrap(), None);
            store.close().await;
        }
    }

    /// 0012 rebuilds `admin`, and dropping the old table cascades to
    /// `admin_totp`: the admin and its TOTP key survive it, and a hash the
    /// old check took with an uppercase prefix is kept, in lowercase.
    #[tokio::test]
    async fn rebuilding_the_admin_table_keeps_the_admin_and_its_totp_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("valycheck.db");
        let options =
            SqliteConnectOptions::new().filename(&path).create_if_missing(true).foreign_keys(true);
        let pool = SqlitePoolOptions::new().connect_with(options).await.unwrap();
        sqlx::migrate!("./migrations").run_to(11, &pool).await.unwrap();
        for sql in [
            "INSERT INTO admin (id, username, password_hash) VALUES (1, 'root', '$ARGON2ID$v=19$x')",
            "INSERT INTO admin_totp (id, secret, last_step) \
             VALUES (1, X'07070707070707070707070707070707', 5)",
        ] {
            sqlx::query(sql).execute(&pool).await.unwrap();
        }
        pool.close().await;
        let store = Store::open(&path).await.unwrap();
        let admin =
            Admin { username: "root".to_owned(), password_hash: "$argon2id$v=19$x".to_owned() };
        assert_eq!(store.admin().await.unwrap(), Some(admin));
        let totp = store.totp().await.unwrap().expect("the TOTP key survives the rebuild");
        assert_eq!((totp.secret.expose(), totp.last_step), (&[7; 16][..], 5));
        store.close().await;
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
