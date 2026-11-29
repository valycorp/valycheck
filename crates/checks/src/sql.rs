//! The Postgres and MySQL checks: a connection that runs the check's query
//! within its timeout.

use std::{
    future::Future,
    str::FromStr,
    time::{Duration, Instant},
};

use sqlx::{
    AssertSqlSafe, ConnectOptions, Connection, Executor, mysql::MySqlConnectOptions,
    postgres::PgConnectOptions,
};
use tokio::time;
use valycheck_core::{DatabaseCheck, Outcome};

use crate::{down, up};

/// Connects to the check's Postgres server and runs its query.
///
/// Dropping the connection when the probe times out does not cancel the query
/// on the server, so the server must stop it itself: the check always sets its
/// own timeout as the session's `statement_timeout` before the query, which
/// overrides any `statement_timeout` the URL sets.
pub(crate) async fn postgres(check: &DatabaseCheck) -> Outcome {
    match PgConnectOptions::from_str(&check.url) {
        Ok(options) => {
            let setup = statement_timeout_sql(check.timeout.as_duration());
            probe(check, options, Some(setup)).await
        }
        Err(err) => down(format!("invalid Postgres URL: {err}")),
    }
}

/// The statement that sets a Postgres session's `statement_timeout` to
/// `timeout` (at least 1ms, as 0 would turn it off).
fn statement_timeout_sql(timeout: Duration) -> String {
    format!("SET statement_timeout = {}", timeout.as_millis().max(1))
}

/// Connects to the check's MySQL server and runs its query.
pub(crate) async fn mysql(check: &DatabaseCheck) -> Outcome {
    match MySqlConnectOptions::from_str(&check.url) {
        Ok(options) => probe(check, options, None).await,
        Err(err) => down(format!("invalid MySQL URL: {err}")),
    }
}

/// Connects with `options`, runs `setup` (if any) and then the check's query
/// as simple (unprepared) statements and closes the connection. Up when all of it ends within the
/// timeout; any error is the down reason. The reason never holds the URL,
/// which may hold a password.
async fn probe<O>(check: &DatabaseCheck, options: O, setup: Option<String>) -> Outcome
where
    O: ConnectOptions,
    O::Connection: Sized,
    for<'c> &'c mut O::Connection: Executor<'c, Database = <O::Connection as Connection>::Database>,
{
    let timeout = check.timeout.as_duration();
    let start = Instant::now();
    let session = async {
        let mut conn = options.connect().await.map_err(|e| format!("connecting failed: {e}"))?;
        if let Some(setup) = setup {
            let setup = sqlx::raw_sql(AssertSqlSafe(setup));
            setup
                .execute(&mut conn)
                .await
                .map_err(|e| format!("setting up the session failed: {e}"))?;
        }
        // The query is the admin's own text, run as written, like psql's `-c`.
        let query = sqlx::raw_sql(AssertSqlSafe(check.query.clone()));
        query.execute(&mut conn).await.map_err(|e| format!("the query failed: {e}"))?;
        conn.close().await.map_err(|e| format!("closing the connection failed: {e}"))
    };
    finish(timeout, start, session).await
}

/// The outcome of `session`, cut short after `timeout`.
pub(crate) async fn finish(
    timeout: Duration,
    start: Instant,
    session: impl Future<Output = Result<(), String>>,
) -> Outcome {
    match time::timeout(timeout, session).await {
        Ok(Ok(())) => up(start.elapsed()),
        Ok(Err(reason)) => down(reason),
        Err(_elapsed) => down(format!("timed out after {timeout:?}")),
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

    fn check(url: &str, query: &str, timeout: Interval) -> DatabaseCheck {
        DatabaseCheck { url: url.to_owned(), query: query.to_owned(), timeout }
    }

    fn quick(url: &str) -> DatabaseCheck {
        check(url, DatabaseCheck::DEFAULT_QUERY, "300ms".parse().unwrap())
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

    fn timeout() -> Interval {
        DatabaseCheck::DEFAULT_TIMEOUT
    }

    #[tokio::test]
    #[ignore = "starts a Postgres container: needs Docker (ops qa runs it)"]
    async fn postgres_container() {
        let env = [&*format!("POSTGRES_PASSWORD={PASSWORD}")];
        let Some(db) = Container::start("postgres:17-alpine", 5432, &env, &[]) else { return };
        let url = format!("postgres://postgres:{PASSWORD}@{}/postgres", db.addr);
        let ok = check(&url, DatabaseCheck::DEFAULT_QUERY, timeout());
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
        let denied = postgres(&check(&wrong, DatabaseCheck::DEFAULT_QUERY, timeout())).await;
        assert!(reason(&denied).contains("password authentication failed"), "{denied:?}");
        assert!(!reason(&denied).contains(PASSWORD), "{denied:?}");
    }

    #[tokio::test]
    #[ignore = "starts a MySQL container: needs Docker (ops qa runs it)"]
    async fn mysql_container() {
        let env = [&*format!("MYSQL_ROOT_PASSWORD={PASSWORD}"), "MYSQL_DATABASE=app"];
        let Some(db) = Container::start("mysql:8.4", 3306, &env, &[]) else { return };
        let url = format!("mysql://root:{PASSWORD}@{}/app", db.addr);
        let ok = check(&url, DatabaseCheck::DEFAULT_QUERY, timeout());
        let up = until_up(|| mysql(&ok)).await;
        assert_eq!(up.verdict, Verdict::Up);

        let bad = mysql(&check(&url, "SELECT * FROM missing", timeout())).await;
        assert!(reason(&bad).starts_with("the query failed"), "{bad:?}");
        assert!(reason(&bad).contains("missing"), "{bad:?}");

        let wrong = format!("mysql://root:wrong-{PASSWORD}@{}/app", db.addr);
        let denied = mysql(&check(&wrong, DatabaseCheck::DEFAULT_QUERY, timeout())).await;
        assert!(reason(&denied).contains("Access denied"), "{denied:?}");
        assert!(!reason(&denied).contains(PASSWORD), "{denied:?}");
    }
}
