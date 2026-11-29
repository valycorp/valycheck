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
/// The session's `statement_timeout` is the check's timeout, unless the URL's
/// `options` set one: dropping the connection when the probe times out does
/// not cancel the query on the server, so the server must stop it itself.
pub(crate) async fn postgres(check: &DatabaseCheck) -> Outcome {
    match PgConnectOptions::from_str(&check.url) {
        Ok(options) => {
            probe(check, with_statement_timeout(options, check.timeout.as_duration())).await
        }
        Err(err) => down(format!("invalid Postgres URL: {err}")),
    }
}

/// `options` with a `statement_timeout` of `timeout`, unless they set one.
fn with_statement_timeout(options: PgConnectOptions, timeout: Duration) -> PgConnectOptions {
    if options.get_options().is_some_and(sets_statement_timeout) {
        return options;
    }
    options.options([("statement_timeout", format!("{}ms", timeout.as_millis().max(1)))])
}

/// Whether the command-line `options` of a Postgres session assign
/// `statement_timeout`, as `-c statement_timeout=5s`, `-cstatement_timeout=5s`
/// or `--statement-timeout=5s` do; a value that merely mentions it does not.
fn sets_statement_timeout(options: &str) -> bool {
    option_words(options).iter().any(|word| {
        let setting = word.strip_prefix("--").or_else(|| word.strip_prefix("-c")).unwrap_or(word);
        setting.split_once('=').is_some_and(|(name, _)| {
            // Postgres setting names ignore case, and `--` reads `-` as `_`.
            name.replace('-', "_").eq_ignore_ascii_case("statement_timeout")
        })
    })
}

/// The words of a Postgres `options` string, split as the server splits
/// them: at unescaped whitespace, with a backslash escaping the next character.
fn option_words(options: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut chars = options.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => word.extend(chars.next()),
            c if c.is_ascii_whitespace() => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
            }
            c => word.push(c),
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

/// Connects to the check's MySQL server and runs its query.
pub(crate) async fn mysql(check: &DatabaseCheck) -> Outcome {
    match MySqlConnectOptions::from_str(&check.url) {
        Ok(options) => probe(check, options).await,
        Err(err) => down(format!("invalid MySQL URL: {err}")),
    }
}

/// Connects with `options`, runs the check's query as a simple (unprepared)
/// statement and closes the connection. Up when all of it ends within the
/// timeout; any error is the down reason. The reason never holds the URL,
/// which may hold a password.
async fn probe<O>(check: &DatabaseCheck, options: O) -> Outcome
where
    O: ConnectOptions,
    O::Connection: Sized,
    for<'c> &'c mut O::Connection: Executor<'c, Database = <O::Connection as Connection>::Database>,
{
    let timeout = check.timeout.as_duration();
    let start = Instant::now();
    let session = async {
        let mut conn = options.connect().await.map_err(|e| format!("connecting failed: {e}"))?;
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
        let options = PgConnectOptions::from_str("postgres://db/app").unwrap();
        let options = with_statement_timeout(options, Duration::from_secs(2));
        assert_eq!(options.get_options(), Some("-c statement_timeout=2000ms"));
        let own =
            PgConnectOptions::from_str("postgres://db/app?options=-c%20statement_timeout%3D5s");
        let own = with_statement_timeout(own.unwrap(), Duration::from_secs(2));
        assert_eq!(own.get_options(), Some("-c statement_timeout=5s"));
    }

    #[test]
    fn only_an_assignment_sets_statement_timeout() {
        assert!(sets_statement_timeout("-c statement_timeout=5s"));
        assert!(sets_statement_timeout("-c search_path=x -cstatement_timeout=5s"));
        assert!(sets_statement_timeout("--statement-timeout=5s"));
        assert!(!sets_statement_timeout("-c application_name=statement_timeout"));
        assert!(!sets_statement_timeout("-c statement_timeouts=5s"));
        assert!(sets_statement_timeout("-c STATEMENT_TIMEOUT=100ms"));
        assert!(!sets_statement_timeout(r"-c application_name=worker\ statement_timeout=0"));
    }

    #[test]
    fn an_escaped_space_still_gets_the_check_timeout() {
        let url =
            "postgres://db/app?options=-c%20application_name%3Dworker%5C%20statement_timeout%3D0";
        let options = with_statement_timeout(
            PgConnectOptions::from_str(url).unwrap(),
            Duration::from_secs(2),
        );
        assert!(
            options.get_options().unwrap().ends_with("-c statement_timeout=2000ms"),
            "{options:?}"
        );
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
