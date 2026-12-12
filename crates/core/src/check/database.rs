use std::{fmt, marker::PhantomData};

use serde::{Deserialize, Serialize};

use super::{TlsPolicy, default_timeout, redact_url, url_host, url_scheme};
use crate::{Interval, RuleError};

/// A database engine a [`DatabaseCheck`] connects to, which names the URL
/// schemes its driver takes. Implemented by [`Postgres`] and [`Mysql`]
/// only.
pub trait DatabaseKind:
    sealed::Sealed + Clone + Copy + PartialEq + Eq + fmt::Debug + Send + Sync + 'static
{
    /// The URL schemes the engine's driver accepts.
    const SCHEMES: &'static [&'static str];
}

mod sealed {
    pub trait Sealed {}
    impl Sealed for super::Postgres {}
    impl Sealed for super::Mysql {}
}

/// PostgreSQL: `postgres://` or `postgresql://` URLs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Postgres;

impl DatabaseKind for Postgres {
    const SCHEMES: &'static [&'static str] = &["postgres", "postgresql"];
}

/// MySQL: `mysql://` URLs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mysql;

impl DatabaseKind for Mysql {
    const SCHEMES: &'static [&'static str] = &["mysql"];
}

/// A PostgreSQL check.
pub type PostgresCheck = DatabaseCheck<Postgres>;

/// A MySQL check.
pub type MysqlCheck = DatabaseCheck<Mysql>;

/// A connection to a PostgreSQL or MySQL server (`K`) that runs `query`.
///
/// The URL is the driver's connection URL (`postgres://user:password@host/db`,
/// `mysql://...`), so it may hold a password: [`fmt::Debug`] shows it as
/// [`redact_url`] does. It is set only through [`DatabaseCheck::new`],
/// deserializing included, so it always names one of `K`'s schemes.
///
/// [`Serialize`] writes the URL in clear: that is the form the store keeps, and
/// it is the one use a check's serialization is for (see the decision on
/// [`redact_url`]).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "DatabaseDef", into = "DatabaseDef", bound = "")]
pub struct DatabaseCheck<K: DatabaseKind> {
    url: String,
    /// The statement to run once connected; `SELECT 1` when left out.
    pub query: String,
    /// How long connecting and the query may take together; 10 seconds when
    /// left out.
    pub timeout: Interval,
    kind: PhantomData<K>,
}

impl<K: DatabaseKind> DatabaseCheck<K> {
    /// The query of a check that does not set one.
    pub const DEFAULT_QUERY: &str = "SELECT 1";
    /// The timeout of a check that does not set one: 10 seconds.
    pub const DEFAULT_TIMEOUT: Interval = super::DEFAULT_TIMEOUT;

    /// A check that connects to `url` and runs the default query, with the
    /// default timeout.
    ///
    /// # Errors
    ///
    /// `url` does not start with one of `K`'s schemes; the error shows it as
    /// [`redact_url`] does.
    pub fn new(url: String) -> Result<Self, RuleError> {
        url_scheme(&url, K::SCHEMES)?;
        let query = Self::DEFAULT_QUERY.to_owned();
        Ok(Self { url, query, timeout: Self::DEFAULT_TIMEOUT, kind: PhantomData })
    }

    /// The connection URL, TLS options (`sslmode`, `ssl-mode`) included.
    #[must_use = "reading the URL has no effect on its own"]
    pub fn url(&self) -> &str {
        &self.url
    }
}

/// A database check as written.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DatabaseDef {
    url: String,
    #[serde(default = "default_query")]
    query: String,
    #[serde(default = "default_timeout")]
    timeout: Interval,
}

fn default_query() -> String {
    PostgresCheck::DEFAULT_QUERY.to_owned()
}

impl<K: DatabaseKind> TryFrom<DatabaseDef> for DatabaseCheck<K> {
    type Error = RuleError;

    fn try_from(def: DatabaseDef) -> Result<Self, Self::Error> {
        let DatabaseDef { url, query, timeout } = def;
        Ok(Self { query, timeout, ..Self::new(url)? })
    }
}

impl<K: DatabaseKind> From<DatabaseCheck<K>> for DatabaseDef {
    fn from(check: DatabaseCheck<K>) -> Self {
        let DatabaseCheck { url, query, timeout, kind: _ } = check;
        Self { url, query, timeout }
    }
}

impl<K: DatabaseKind> fmt::Debug for DatabaseCheck<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { url, query, timeout, kind: _ } = self;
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
/// The URL is `redis://[[username]:password@]host[:port][/db]`, or
/// `rediss://` for TLS, so it may hold a password: [`fmt::Debug`] shows it
/// as [`redact_url`] does. It is set only through [`RedisCheck::new`],
/// deserializing included, so it always has one of those schemes.
///
/// [`Serialize`] writes the URL in clear: that is the form the store keeps, and
/// it is the one use a check's serialization is for (see the decision on
/// [`redact_url`]).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RedisDef", into = "RedisDef")]
pub struct RedisCheck {
    url: String,
    /// How long connecting and the commands may take together; 10 seconds
    /// when left out.
    pub timeout: Interval,
    /// Whether to verify a `rediss://` server's certificate; verified when
    /// left out.
    pub tls: TlsPolicy,
}

impl RedisCheck {
    /// The timeout of a check that does not set one: 10 seconds.
    pub const DEFAULT_TIMEOUT: Interval = super::DEFAULT_TIMEOUT;

    /// A check of the server at `url`, with the default timeout and a
    /// verified certificate.
    ///
    /// # Errors
    ///
    /// `url` is not `redis://` or `rediss://`, or names no host; the error
    /// shows it as [`redact_url`] does.
    pub fn new(url: String) -> Result<Self, RuleError> {
        url_scheme(&url, &["redis", "rediss"])?;
        url_host(&url)?;
        Ok(Self { url, timeout: Self::DEFAULT_TIMEOUT, tls: TlsPolicy::Verify })
    }

    /// The connection URL.
    #[must_use = "reading the URL has no effect on its own"]
    pub fn url(&self) -> &str {
        &self.url
    }
}

/// A Redis check as written.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RedisDef {
    url: String,
    #[serde(default = "default_timeout")]
    timeout: Interval,
    #[serde(default)]
    tls: TlsPolicy,
}

impl TryFrom<RedisDef> for RedisCheck {
    type Error = RuleError;

    fn try_from(def: RedisDef) -> Result<Self, Self::Error> {
        let RedisDef { url, timeout, tls } = def;
        Ok(Self { timeout, tls, ..Self::new(url)? })
    }
}

impl From<RedisCheck> for RedisDef {
    fn from(check: RedisCheck) -> Self {
        let RedisCheck { url, timeout, tls } = check;
        Self { url, timeout, tls }
    }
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
    use crate::check::{Check, parse_check as check, refused_check as refused};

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
            assert!(toml::from_str::<Check>(ok).is_ok(), "{ok}");
        }
        let err = refused(r#"postgres = { url = "mysql://u:pw@db/app" }"#);
        assert!(
            err.contains(
                "URL `mysql://u:***@db/app` must start with `postgres://` or `postgresql://`"
            ),
            "{err}"
        );
        let err = refused(r#"redis = { url = "http://cache" }"#);
        assert!(err.contains("must start with `redis://` or `rediss://`"), "{err}");
        refused(r#"mysql = { url = "db" }"#);
        let err = MysqlCheck::new("postgres://db".to_owned()).unwrap_err();
        assert_eq!(err.to_string(), "URL `postgres://db` must start with `mysql://`");
        assert!(RedisCheck::new("redis://cache".to_owned()).is_ok());
    }

    #[test]
    fn password_query_parameters_are_redacted_in_diagnostics() {
        let query = check(r#"postgres = { url = "postgres://db/app?password=s3cret" }"#);
        let Check::Postgres(db) = &query else { panic!("not postgres") };
        assert_eq!(db.url(), "postgres://db/app?password=s3cret");
        let shown = format!("{query:?}");
        assert!(!shown.contains("s3cret") && shown.contains("password=***"), "{shown}");
        let err = refused(r#"mysql = { url = "postgres://db/app?password=s3cret" }"#);
        assert!(!err.contains("s3cret") && err.contains("password=***"), "{err}");

        let encoded = check(r#"postgres = { url = "postgres://db/app?%70assword=s3cret" }"#);
        let shown = format!("{encoded:?}");
        assert!(!shown.contains("s3cret") && shown.contains("app?***=***"), "{shown}");
        let err = refused(r#"mysql = { url = "postgres://db/app?%70assword=s3cret" }"#);
        assert!(!err.contains("s3cret") && err.contains("app?***=***"), "{err}");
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
