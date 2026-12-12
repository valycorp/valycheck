//! The Postgres and MySQL checks: a connection that runs the check's query
//! within its timeout.
//!
//! Dropping the connection when the probe times out does not cancel the query
//! on the server, so the server must stop it itself: each session first sets
//! the check's timeout as the server's own statement limit.

use std::{
    fmt,
    str::FromStr,
    time::{Duration, Instant},
};

use sqlx::{
    AssertSqlSafe, ConnectOptions, Connection, Executor, mysql::MySqlConnectOptions,
    postgres::PgConnectOptions,
};
use tokio::time;
use valycheck_core::{DatabaseCheck, DatabaseKind, MysqlCheck, Outcome, PostgresCheck};

use crate::{down, up, within};

/// Statements a session runs before the check's query, so that the server
/// stops a statement that outlives the check's timeout.
struct Setup {
    /// Tried in order until the server accepts one.
    statements: Vec<String>,
    /// Whether a server that accepts none of them is down. When not, the
    /// query runs with no server-side limit.
    required: bool,
}

/// Why a database session failed; its `Display` is the reason the check is
/// down. It never holds the URL, which may hold a password.
#[derive(Debug)]
enum Error {
    Connect(sqlx::Error),
    Setup(sqlx::Error),
    Query(sqlx::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Connect(err) => write!(f, "connecting failed: {err}"),
            Self::Setup(err) => write!(f, "setting up the session failed: {err}"),
            Self::Query(err) => write!(f, "the query failed: {err}"),
        }
    }
}

impl std::error::Error for Error {}

/// Connects to the check's Postgres server and runs its query.
///
/// The check always sets its own timeout as the session's
/// `statement_timeout` before the query, which overrides any
/// `statement_timeout` the URL sets.
pub(crate) async fn postgres(check: &PostgresCheck) -> Outcome {
    match PgConnectOptions::from_str(check.url()) {
        Ok(options) => {
            let statement = statement_timeout_sql(check.timeout.as_duration());
            probe(check, options, Setup { statements: vec![statement], required: true }).await
        }
        Err(err) => down(format!("invalid Postgres URL: {err}")),
    }
}

/// The statement that sets a Postgres session's `statement_timeout` to
/// `timeout` (at least 1ms, as 0 would turn it off).
fn statement_timeout_sql(timeout: Duration) -> String {
    format!("SET statement_timeout = {}", timeout.as_millis().max(1))
}

/// Connects to the check's MySQL or MariaDB server and runs its query.
///
/// The session first bounds its statements to the check's timeout with
/// MySQL's `max_execution_time` (which covers `SELECT` statements only) or,
/// when the server rejects that, MariaDB's `max_statement_time`. A server
/// that accepts neither still runs the query, with no server-side limit.
pub(crate) async fn mysql(check: &MysqlCheck) -> Outcome {
    match MySqlConnectOptions::from_str(check.url()) {
        Ok(options) => {
            let statements = mysql_timeout_sql(check.timeout.as_duration());
            probe(check, options, Setup { statements, required: false }).await
        }
        Err(err) => down(format!("invalid MySQL URL: {err}")),
    }
}

/// The statements that bound a MySQL session's statements to `timeout` (at
/// least 1ms, as 0 turns the limit off): MySQL's `max_execution_time` in
/// milliseconds, then MariaDB's `max_statement_time` in seconds.
fn mysql_timeout_sql(timeout: Duration) -> Vec<String> {
    let timeout = timeout.max(Duration::from_millis(1));
    vec![
        format!("SET SESSION max_execution_time = {}", timeout.as_millis()),
        format!("SET SESSION max_statement_time = {:.3}", timeout.as_secs_f64()),
    ]
}

/// Connects with `options`, runs `setup` and then the check's query as
/// simple (unprepared) statements, then closes the connection. Up when the
/// query ends within the timeout; any error before then is the down reason.
///
/// The close is attempted in what is left of the timeout, but its outcome
/// does not count: the server has already run the query, so a farewell that
/// fails or is slow must not turn a passed check down, as with the SMTP,
/// MQTT and WebSocket checks.
async fn probe<K, O>(check: &DatabaseCheck<K>, options: O, setup: Setup) -> Outcome
where
    K: DatabaseKind,
    O: ConnectOptions,
    O::Connection: Sized,
    for<'c> &'c mut O::Connection: Executor<'c, Database = <O::Connection as Connection>::Database>,
{
    let timeout = check.timeout.as_duration();
    let start = Instant::now();
    let session = async {
        let mut conn = options.connect().await.map_err(Error::Connect)?;
        for statement in setup.statements {
            match sqlx::raw_sql(AssertSqlSafe(statement)).execute(&mut conn).await {
                Ok(_) => break,
                Err(err) if setup.required => return Err(Error::Setup(err)),
                // An older or other server without this setting: try the next.
                Err(_unsupported) => {}
            }
        }
        // The query is the admin's own text, run as written, like psql's `-c`.
        let query = sqlx::raw_sql(AssertSqlSafe(check.query.clone()));
        query.execute(&mut conn).await.map_err(Error::Query)?;
        Ok::<_, Error>(conn)
    };
    match within(timeout, None, session).await {
        Ok(conn) => {
            let latency = start.elapsed();
            let _ = time::timeout(timeout.saturating_sub(latency), conn.close()).await;
            up(latency)
        }
        Err(outcome) => outcome,
    }
}

#[cfg(test)]
mod tests {
    use tokio::net::TcpListener;
    use valycheck_core::{Interval, Verdict};

    use super::*;
    use crate::{
        container::{Container, until_up},
        tests::reason,
    };

    const PASSWORD: &str = "s3cret-pw";

    fn check<K: DatabaseKind>(url: &str, query: &str, timeout: Interval) -> DatabaseCheck<K> {
        let mut check = DatabaseCheck::new(url.to_owned()).unwrap();
        check.query = query.to_owned();
        check.timeout = timeout;
        check
    }

    fn quick<K: DatabaseKind>(url: &str) -> DatabaseCheck<K> {
        check(url, PostgresCheck::DEFAULT_QUERY, "300ms".parse().unwrap())
    }

    #[tokio::test]
    async fn a_closed_port_is_down() {
        let port = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port();
        let pg = postgres(&quick(&format!("postgres://u:{PASSWORD}@127.0.0.1:{port}/db"))).await;
        let my = mysql(&quick(&format!("mysql://u:{PASSWORD}@127.0.0.1:{port}/db"))).await;
        for outcome in [pg, my] {
            assert!(reason(&outcome).starts_with("connecting failed"), "{outcome:?}");
            assert!(!reason(&outcome).contains(PASSWORD), "{outcome:?}");
        }
    }

    /// A server that takes the connection but never speaks: the timeout
    /// covers the whole handshake.
    #[tokio::test]
    async fn a_silent_server_times_out() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let pg = postgres(&quick(&format!("postgres://u@127.0.0.1:{port}/db"))).await;
        let my = mysql(&quick(&format!("mysql://u@127.0.0.1:{port}/db"))).await;
        for outcome in [pg, my] {
            assert_eq!(reason(&outcome), "timed out after 300ms", "{outcome:?}");
        }
    }

    #[tokio::test]
    async fn an_invalid_url_is_down() {
        let outcome = postgres(&quick("postgres://[::1")).await;
        assert!(reason(&outcome).starts_with("invalid Postgres URL"), "{outcome:?}");
        let outcome = mysql(&quick("mysql://h:notaport/db")).await;
        assert!(reason(&outcome).starts_with("invalid MySQL URL"), "{outcome:?}");
    }

    #[test]
    fn postgres_sessions_get_the_check_timeout_as_statement_timeout() {
        assert_eq!(statement_timeout_sql(Duration::from_secs(2)), "SET statement_timeout = 2000");
        assert_eq!(statement_timeout_sql(Duration::ZERO), "SET statement_timeout = 1");
    }

    #[test]
    fn mysql_sessions_get_the_check_timeout_as_their_statement_limit() {
        assert_eq!(
            mysql_timeout_sql(Duration::from_secs(2)),
            ["SET SESSION max_execution_time = 2000", "SET SESSION max_statement_time = 2.000"]
        );
        assert_eq!(
            mysql_timeout_sql(Duration::ZERO),
            ["SET SESSION max_execution_time = 1", "SET SESSION max_statement_time = 0.001"]
        );
    }

    fn timeout() -> Interval {
        PostgresCheck::DEFAULT_TIMEOUT
    }

    #[tokio::test]
    #[ignore = "starts a Postgres container: needs Docker (ops qa runs it)"]
    async fn postgres_container() {
        let env = [&*format!("POSTGRES_PASSWORD={PASSWORD}")];
        let Some(db) = Container::start("postgres:17-alpine", 5432, &env, &[]) else { return };
        let url = format!("postgres://postgres:{PASSWORD}@{}/postgres", db.addr);
        let ok = check(&url, PostgresCheck::DEFAULT_QUERY, timeout());
        let up = until_up(|| postgres(&ok)).await;
        assert!(up.latency.is_some());

        let bad = postgres(&check(&url, "SELECT * FROM missing", timeout())).await;
        assert!(reason(&bad).starts_with("the query failed"), "{bad:?}");
        assert!(reason(&bad).contains("missing"), "{bad:?}");

        // The check's timeout (10s) overrides the URL's statement_timeout (0, none).
        let lax = format!("{url}?options=-c%20statement_timeout%3D0");
        let asserts = "DO $$ BEGIN IF current_setting('statement_timeout') <> '10s' THEN \
                       RAISE EXCEPTION 'statement_timeout is %', current_setting('statement_timeout'); \
                       END IF; END $$";
        let set = postgres(&check(&lax, asserts, timeout())).await;
        assert_eq!(set.verdict, Verdict::Up, "{set:?}");

        let wrong = format!("postgres://postgres:wrong-{PASSWORD}@{}/postgres", db.addr);
        let denied = postgres(&check(&wrong, PostgresCheck::DEFAULT_QUERY, timeout())).await;
        assert!(reason(&denied).contains("password authentication failed"), "{denied:?}");
        assert!(!reason(&denied).contains(PASSWORD), "{denied:?}");
    }

    #[tokio::test]
    #[ignore = "starts a MySQL container: needs Docker (ops qa runs it)"]
    async fn mysql_container() {
        let env = [&*format!("MYSQL_ROOT_PASSWORD={PASSWORD}"), "MYSQL_DATABASE=app"];
        let Some(db) = Container::start("mysql:8.4", 3306, &env, &[]) else { return };
        let url = format!("mysql://root:{PASSWORD}@{}/app", db.addr);
        let ok = check(&url, PostgresCheck::DEFAULT_QUERY, timeout());
        let up = until_up(|| mysql(&ok)).await;
        assert_eq!(up.verdict, Verdict::Up);

        let bad = mysql(&check(&url, "SELECT * FROM missing", timeout())).await;
        assert!(reason(&bad).starts_with("the query failed"), "{bad:?}");
        assert!(reason(&bad).contains("missing"), "{bad:?}");

        // The check's timeout (10s) bounds the session's statements: the
        // subquery yields a second row, an error, unless it is set.
        let asserts = "SELECT (SELECT 1 UNION ALL SELECT 2 FROM DUAL \
                       WHERE @@SESSION.max_execution_time <> 10000)";
        let set = mysql(&check(&url, asserts, timeout())).await;
        assert_eq!(set.verdict, Verdict::Up, "{set:?}");

        let wrong = format!("mysql://root:wrong-{PASSWORD}@{}/app", db.addr);
        let denied = mysql(&check(&wrong, PostgresCheck::DEFAULT_QUERY, timeout())).await;
        assert!(reason(&denied).contains("Access denied"), "{denied:?}");
        assert!(!reason(&denied).contains(PASSWORD), "{denied:?}");
    }

    /// MariaDB has no `max_execution_time`: the check falls back to
    /// `max_statement_time`, and the rejected statement does not make the
    /// server down.
    #[tokio::test]
    #[ignore = "starts a MariaDB container: needs Docker (ops qa runs it)"]
    async fn mariadb_container() {
        let env = [&*format!("MARIADB_ROOT_PASSWORD={PASSWORD}"), "MARIADB_DATABASE=app"];
        let Some(db) = Container::start("mariadb:11", 3306, &env, &[]) else { return };
        let url = format!("mysql://root:{PASSWORD}@{}/app", db.addr);
        let ok = check(&url, PostgresCheck::DEFAULT_QUERY, timeout());
        let up = until_up(|| mysql(&ok)).await;
        assert_eq!(up.verdict, Verdict::Up);

        let asserts = "SELECT (SELECT 1 UNION ALL SELECT 2 FROM DUAL \
                       WHERE @@SESSION.max_statement_time <> 10)";
        let set = mysql(&check(&url, asserts, timeout())).await;
        assert_eq!(set.verdict, Verdict::Up, "{set:?}");
    }
}
