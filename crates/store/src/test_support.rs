//! Databases for the store's tests: SQLite in a temp dir, or Postgres in Docker.

use std::{
    assert_matches,
    fmt::Write as _,
    future::Future,
    pin::Pin,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::Duration,
};

use sqlx::{AssertSqlSafe, PgPool, error::ErrorKind};
use tempfile::TempDir;
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::{
        TcpListener, TcpStream,
        tcp::{OwnedReadHalf, OwnedWriteHalf},
    },
    time::{Instant, sleep},
};

use crate::{Database, Pool, PostgresUrl, Store};

/// One case of the store suite, run against a backend's databases.
pub type Case = for<'a> fn(&'a TestDb) -> Pin<Box<dyn Future<Output = ()> + 'a>>;

const PASSWORD: &str = "valycheck-test";

const READY_WITHIN: Duration = Duration::from_secs(120);

/// A store on a fresh SQLite database, removed when the guard drops.
pub async fn fresh() -> (Store, TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("valycheck.db")).await.unwrap();
    (store, dir)
}

/// Runs `sql` directly, past the store's own checks, as a hand edit would.
pub async fn execute(store: &Store, sql: &str) -> Result<(), sqlx::Error> {
    let sql = AssertSqlSafe(sql.to_owned());
    with_pool!(store, pool => sqlx::query(sql).execute(pool).await.map(drop))
}

/// Asserts the database refuses `sql` for breaking a `CHECK` constraint, not another error.
pub async fn assert_check_refuses(store: &Store, sql: &str) {
    let result = execute(store, sql).await;
    assert_matches!(
        result,
        Err(sqlx::Error::Database(ref e)) if e.kind() == ErrorKind::CheckViolation,
        "{sql}"
    );
}

/// `bytes` as a literal of the backend's binary type.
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

/// Runs `n` calls at once, each on its own task and connection; results in call order.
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

/// Where a case makes its databases; [`TestDb::reopen`] reopens the latest, as a restart does.
pub enum TestDb {
    Sqlite { dir: TempDir, made: AtomicU32 },
    Postgres { _container: Container, server: String, admin: PgPool, made: AtomicU32 },
}

impl TestDb {
    pub fn sqlite() -> Self {
        Self::Sqlite { dir: tempfile::tempdir().unwrap(), made: AtomicU32::new(0) }
    }

    /// A Postgres server in a new container; `None` without a Docker daemon.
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

    /// A new Postgres database behind a proxy silenced once the flag is set; `None` on SQLite.
    pub async fn fresh_behind_proxy(&self) -> Option<(PostgresUrl, Arc<AtomicBool>)> {
        let Self::Postgres { server, .. } = self else { return None };
        self.fresh().await.close().await;
        let Self::Postgres { made, .. } = self else { return None };
        let n = made.load(Ordering::SeqCst);
        let (prefix, addr) = server.rsplit_once('@').unwrap();
        let (proxy, silent) = silencing_proxy(addr.to_owned()).await;
        Some((format!("{prefix}@{proxy}/test_{n}").parse().unwrap(), silent))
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

/// A loopback TCP proxy to `upstream` that, once the flag is set, silently drops traffic.
async fn silencing_proxy(upstream: String) -> (String, Arc<AtomicBool>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let silent = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&silent);
    tokio::spawn(async move {
        while let Ok((client, _)) = listener.accept().await {
            let Ok(server) = TcpStream::connect(&upstream).await else { continue };
            let ((client_read, client_write), (server_read, server_write)) =
                (client.into_split(), server.into_split());
            tokio::spawn(forward(client_read, server_write, Arc::clone(&flag)));
            tokio::spawn(forward(server_read, client_write, Arc::clone(&flag)));
        }
    });
    (addr, silent)
}

async fn forward(mut from: OwnedReadHalf, mut to: OwnedWriteHalf, silent: Arc<AtomicBool>) {
    let mut buf = vec![0; 8192];
    loop {
        let n = match from.read(&mut buf).await {
            Ok(0) | Err(_) => return,
            Ok(n) => n,
        };
        if !silent.load(Ordering::SeqCst) && to.write_all(&buf[..n]).await.is_err() {
            return;
        }
    }
}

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
    /// Starts `image`, publishing `port` on a free loopback port; `None` without Docker.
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

fn docker(args: &[&str]) -> Result<String, String> {
    let output = Command::new("docker").args(args).output().map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).into_owned())
    }
}

/// `secs` seconds after a fixed instant, for distinct, ordered timestamps.
pub fn at(secs: i64) -> jiff::Timestamp {
    jiff::Timestamp::from_second(secs.checked_add(1_800_000_000).unwrap()).unwrap()
}
