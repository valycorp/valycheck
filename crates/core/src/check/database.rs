use std::fmt;

use serde::{Deserialize, Serialize};

use super::{TlsPolicy, default_timeout, redact_url};
use crate::Interval;

/// A connection to a PostgreSQL or MySQL server that runs `query`.
///
/// `url` is the driver's connection URL (`postgres://user:password@host/db`,
/// `mysql://...`), so it may hold a password: [`fmt::Debug`] shows it as
/// [`redact_url`] does.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DatabaseCheck {
    /// The connection URL, TLS options (`sslmode`, `ssl-mode`) included.
    pub url: String,
    /// The statement to run once connected; `SELECT 1` when left out.
    #[serde(default = "default_query")]
    pub query: String,
    /// How long connecting and the query may take together; 10 seconds when
    /// left out.
    #[serde(default = "default_timeout")]
    pub timeout: Interval,
}

impl DatabaseCheck {
    /// The query of a check that does not set one.
    pub const DEFAULT_QUERY: &str = "SELECT 1";
    /// The timeout of a check that does not set one: 10 seconds.
    pub const DEFAULT_TIMEOUT: Interval = super::DEFAULT_TIMEOUT;
}

fn default_query() -> String {
    DatabaseCheck::DEFAULT_QUERY.to_owned()
}

impl fmt::Debug for DatabaseCheck {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { url, query, timeout } = self;
        f.debug_struct("DatabaseCheck")
            .field("url", &redact_url(url))
            .field("query", query)
            .field("timeout", timeout)
            .finish()
    }
}

/// A connection to a Redis server that answers `PING`, after `AUTH` and
/// `SELECT` when the URL asks for them.
///
/// `url` is `redis://[[username]:password@]host[:port][/db]`, or `rediss://`
/// for TLS, so it may hold a password: [`fmt::Debug`] shows it as
/// [`redact_url`] does.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RedisCheck {
    /// The connection URL.
    pub url: String,
    /// How long connecting and the commands may take together; 10 seconds
    /// when left out.
    #[serde(default = "default_timeout")]
    pub timeout: Interval,
    /// Whether to verify a `rediss://` server's certificate; verified when
    /// left out.
    #[serde(default)]
    pub tls: TlsPolicy,
}

impl fmt::Debug for RedisCheck {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { url, timeout, tls } = self;
        f.debug_struct("RedisCheck")
            .field("url", &redact_url(url))
            .field("timeout", timeout)
            .field("tls", tls)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check::{Check, parse_check as check};

    #[test]
    fn database_checks_deserialize_with_their_defaults() {
        let Check::Postgres(pg) = check(r#"postgres = { url = "postgres://db/app" }"#) else {
            panic!("not postgres");
        };
        assert_eq!(pg.query, "SELECT 1");
        assert_eq!(pg.timeout, Interval::from_secs(10));
        let mysql = check(r#"mysql = { url = "mysql://db/app", query = "DO 1", timeout = "2s" }"#);
        let Check::Mysql(mysql) = mysql else { panic!("not mysql") };
        assert_eq!((mysql.query.as_str(), mysql.timeout), ("DO 1", Interval::from_secs(2)));
        let Check::Redis(redis) = check(r#"redis = { url = "redis://cache" }"#) else {
            panic!("not redis");
        };
        assert_eq!((redis.timeout, redis.tls), (Interval::from_secs(10), TlsPolicy::Verify));
        assert!(toml::from_str::<Check>(r#"redis = { url = "redis://c", query = "x" }"#).is_err());
    }

    #[test]
    fn database_checks_round_trip_and_name_their_kind() {
        for (text, kind) in [
            (r#"postgres = { url = "postgres://db/app", query = "SELECT 2" }"#, "postgres"),
            (r#"mysql = { url = "mysql://db/app" }"#, "mysql"),
            (r#"redis = { url = "redis://cache/1" }"#, "redis"),
            (r#"redis = { url = "rediss://cache/1", tls = "insecure" }"#, "redis"),
        ] {
            let parsed = check(text);
            assert_eq!(parsed.kind(), kind);
            assert_eq!(check(&toml::to_string(&parsed).unwrap()), parsed);
        }
    }

    #[test]
    fn database_urls_must_name_their_kinds_scheme() {
        for ok in [
            r#"postgres = { url = "postgres://db/app" }"#,
            r#"postgres = { url = "postgresql://db/app" }"#,
            r#"mysql = { url = "mysql://db/app" }"#,
            r#"redis = { url = "redis://cache" }"#,
            r#"redis = { url = "rediss://cache" }"#,
        ] {
            assert_eq!(check(ok).check_rules(), Ok(()), "{ok}");
        }
        let err = check(r#"postgres = { url = "mysql://u:pw@db/app" }"#).check_rules().unwrap_err();
        assert_eq!(
            err.to_string(),
            "URL `mysql://u:***@db/app` must start with `postgres://` or `postgresql://`"
        );
        let err = check(r#"redis = { url = "http://cache" }"#).check_rules().unwrap_err();
        assert!(err.to_string().ends_with("must start with `redis://` or `rediss://`"), "{err}");
        assert!(check(r#"mysql = { url = "db" }"#).check_rules().is_err());
    }

    #[test]
    fn password_query_parameters_are_redacted_in_diagnostics() {
        let query = check(r#"postgres = { url = "postgres://db/app?password=s3cret" }"#);
        let Check::Postgres(db) = &query else { panic!("not postgres") };
        assert_eq!(db.url, "postgres://db/app?password=s3cret");
        let shown = format!("{query:?}");
        assert!(!shown.contains("s3cret") && shown.contains("password=***"), "{shown}");
        let err = check(r#"mysql = { url = "postgres://db/app?password=s3cret" }"#)
            .check_rules()
            .unwrap_err()
            .to_string();
        assert!(!err.contains("s3cret") && err.contains("password=***"), "{err}");

        let encoded = check(r#"postgres = { url = "postgres://db/app?%70assword=s3cret" }"#);
        let shown = format!("{encoded:?}");
        assert!(!shown.contains("s3cret") && shown.contains("password=***"), "{shown}");
        let err = check(r#"mysql = { url = "postgres://db/app?%70assword=s3cret" }"#)
            .check_rules()
            .unwrap_err()
            .to_string();
        assert!(!err.contains("s3cret") && err.contains("password=***"), "{err}");
    }

    #[test]
    fn userinfo_passwords_are_redacted_in_debug_output() {
        let pg = check(r#"postgres = { url = "postgres://app:s3cret@db/app" }"#);
        let redis = check(r#"redis = { url = "redis://:s3cret@cache" }"#);
        for shown in [format!("{pg:?}"), format!("{redis:?}")] {
            assert!(!shown.contains("s3cret"), "{shown}");
            assert!(shown.contains(":***@"), "{shown}");
        }
    }
}
