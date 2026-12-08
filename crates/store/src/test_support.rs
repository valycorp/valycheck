//! Databases for the store's tests: SQLite files in a temporary directory,
//! or Postgres databases on a server in a throwaway Docker container.
//!
//! The Postgres run is `#[ignore]`d, so `ops test` needs no Docker; `ops qa`
//! (and so CI) runs it through `test-ignored`. Without a Docker daemon it is
//! skipped, saying so, except under CI (`CI` set), where that is a failure.

use std::{
    assert_matches,
    fmt::Write as _,
    future::Future,
    pin::Pin,
    process::Command,
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};

use sqlx::{AssertSqlSafe, PgPool, error::ErrorKind};
use tempfile::TempDir;
use tokio::time::{Instant, sleep};

use crate::{Database, Pool, Store};

/// One case of the store suite, run against a backend's databases.
pub type Case = for<'a> fn(&'a TestDb) -> Pin<Box<dyn Future<Output = ()> + 'a>>;

/// The Postgres container's superuser password.
const PASSWORD: &str = "valycheck-test";

/// How long the Postgres container may take to accept connections.
const READY_WITHIN: Duration = Duration::from_secs(120);

/// A store on a fresh SQLite database in a temporary directory, removed when
/// the returned guard drops: for the tests of what only SQLite does.
pub async fn fresh() -> (Store, TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("valycheck.db")).await.unwrap();
    (store, dir)
}

/// Runs the statement `sql` on `store`'s database as it is, past the store's
/// own checks, as a hand edit or an older version would write a row.
pub async fn execute(store: &Store, sql: &str) -> Result<(), sqlx::Error> {
    let sql = AssertSqlSafe(sql.to_owned());
    with_pool!(store, pool => sqlx::query(sql).execute(pool).await.map(drop))
}

/// Asserts that the database refuses the statement `sql` for breaking a
/// `CHECK` constraint, and not for some other failure, such as a typo in
/// the SQL or a unique or foreign key constraint.
pub async fn assert_check_refuses(store: &Store, sql: &str) {
    let result = execute(store, sql).await;
    assert_matches!(
        result,
        Err(sqlx::Error::Database(ref e)) if e.kind() == ErrorKind::CheckViolation,
        "{sql}"
    );
}

/// `bytes` as a literal of the backend's binary type: a SQLite blob or a
/// Postgres `bytea`.
pub fn blob(store: &Store, bytes: &[u8]) -> String {
    let hex = bytes.iter().fold(String::new(), |mut hex, byte| {
        write!(hex, "{byte:02x}").unwrap();
        hex
    });
    match store.pool {
        Pool::Sqlite(_) => format!("X'{hex}'"),
        Pool::Postgres(_) => format!("'\\x{hex}'::bytea"),
    }
}

/// Runs `n` calls at once, each on a task of its own, and returns their
/// results in call order. `call(i)` makes the `i`th. Each call gets a pooled
/// connection of its own, so the database sees them concurrently, in no
/// order the test chooses.
pub async fn concurrently<T, F>(n: usize, call: impl Fn(usize) -> F) -> Vec<T>
where
    F: Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    let tasks: Vec<_> = (0..n).map(|i| tokio::spawn(call(i))).collect();
    let mut results = Vec::with_capacity(n);
    for task in tasks {
        results.push(task.await.unwrap());
    }
    results
}

/// Where a case makes its databases: each [`TestDb::fresh`] is a new, empty
/// one, and [`TestDb::reopen`] opens the latest again, as a restart does.
pub enum TestDb {
    /// SQLite files in a temporary directory.
    Sqlite { dir: TempDir, made: AtomicU32 },
    /// Databases on one Postgres server.
    Postgres { _container: Container, server: String, admin: PgPool, made: AtomicU32 },
}

impl TestDb {
    pub fn sqlite() -> Self {
        Self::Sqlite { dir: tempfile::tempdir().unwrap(), made: AtomicU32::new(0) }
    }

    /// A Postgres server in a new container; `None` when there is no Docker
    /// daemon and the test should be skipped.
    pub async fn postgres() -> Option<Self> {
        let password = format!("POSTGRES_PASSWORD={PASSWORD}");
        // Every case opens a pool of its own, so allow plenty of connections.
        let args = ["-c", "max_connections=500"];
        let container = Container::start("postgres:17-alpine", 5432, &[&password], &args)?;
        let server = format!("postgres://postgres:{PASSWORD}@{}", container.addr);
        let admin = connect_when_ready(&format!("{server}/postgres")).await;
        Some(Self::Postgres { _container: container, server, admin, made: AtomicU32::new(0) })
    }

    /// A store on a new, empty database.
    pub async fn fresh(&self) -> Store {
        match self {
            Self::Sqlite { made, .. } => {
                made.fetch_add(1, Ordering::SeqCst);
            }
            Self::Postgres { admin, made, .. } => {
                let n = made.fetch_add(1, Ordering::SeqCst).saturating_add(1);
                let create = AssertSqlSafe(format!("CREATE DATABASE test_{n}"));
                sqlx::query(create).execute(admin).await.unwrap();
            }
        }
        self.reopen().await
    }

    /// The database the latest [`TestDb::fresh`] made, opened again.
    pub async fn reopen(&self) -> Store {
        let database = match self {
            Self::Sqlite { dir, made } => {
                let n = made.load(Ordering::SeqCst);
                Database::Sqlite(dir.path().join(format!("valycheck-{n}.db")))
            }
            Self::Postgres { server, made, .. } => {
                let n = made.load(Ordering::SeqCst);
                Database::Postgres(format!("{server}/test_{n}").parse().unwrap())
            }
        };
        Store::connect(&database).await.unwrap()
    }
}

/// Connects to `url` once the freshly started server accepts connections.
async fn connect_when_ready(url: &str) -> PgPool {
    let start = Instant::now();
    loop {
        match PgPool::connect(url).await {
            Ok(pool) => return pool,
            Err(e) => assert!(start.elapsed() < READY_WITHIN, "Postgres never came up: {e}"),
        }
        sleep(Duration::from_millis(500)).await;
    }
}

/// A running container, removed on drop.
pub struct Container {
    id: String,
    /// `127.0.0.1:<port>`, where the container's port is published.
    addr: String,
}

impl Container {
    /// Starts `image` with `env` and the command `args`, publishing `port`
    /// on a free loopback port. `None` when there is no Docker daemon.
    fn start(image: &str, port: u16, env: &[&str], args: &[&str]) -> Option<Self> {
        if docker(&["version"]).is_err() {
            assert!(
                std::env::var_os("CI").is_none(),
                "CI must run this test, but Docker is unavailable"
            );
            eprintln!("skipped: no Docker daemon to run {image}");
            return None;
        }
        let publish = format!("127.0.0.1::{port}");
        let mut run = vec!["run", "--detach", "--rm", "--publish", &publish];
        for var in env {
            run.extend(["--env", var]);
        }
        run.push(image);
        run.extend(args);
        let id = docker(&run).unwrap();
        let mut container = Self { id, addr: String::new() };
        let mapped = docker(&["port", &container.id, &format!("{port}/tcp")]).unwrap();
        container.addr =
            mapped.lines().find(|line| line.starts_with("127.0.0.1:")).unwrap().to_owned();
        Some(container)
    }
}

impl Drop for Container {
    fn drop(&mut self) {
        let _ = docker(&["rm", "--force", &self.id]);
    }
}

/// Runs `docker args`, returning its trimmed stdout or why it failed.
fn docker(args: &[&str]) -> Result<String, String> {
    let output = Command::new("docker").args(args).output().map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).into_owned())
    }
}

/// The time `secs` seconds after a fixed instant in 2027, for tests that
/// need distinct, ordered timestamps.
pub fn at(secs: i64) -> jiff::Timestamp {
    jiff::Timestamp::from_second(secs.checked_add(1_800_000_000).unwrap()).unwrap()
}
