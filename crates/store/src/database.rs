//! Which database the store lives in.

use std::{fmt, net::IpAddr, path::PathBuf, str::FromStr, time::Duration};

use sqlx::postgres::{PgConnectOptions, PgSslMode};
use valycheck_core::redact_url;

use crate::{LOCK_TIMEOUT, Result, STATEMENT_TIMEOUT};

/// Where the store keeps its data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Database {
    /// A SQLite file, created when missing: the default.
    Sqlite(PathBuf),
    /// A Postgres database, which must exist.
    Postgres(PostgresUrl),
}

impl fmt::Display for Database {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sqlite(path) => write!(f, "SQLite at {}", path.display()),
            Self::Postgres(url) => write!(f, "Postgres at {url}"),
        }
    }
}

/// A `postgres://` or `postgresql://` connection URL.
///
/// It is in the form libpq and sqlx take
/// (`postgres://user:password@host:5432/db?sslmode=require`); what it leaves
/// out comes from the `PG*` environment variables.
///
/// It may hold a password, so [`fmt::Debug`] and [`fmt::Display`] show it as
/// [`redact_url`] does.
///
/// Without an `sslmode` in the URL or `PGSSLMODE`, a server reached over
/// the network is connected to with `sslmode=verify-full`, not sqlx's
/// `prefer` (unverified TLS that falls back to plaintext); a loopback
/// address, `localhost` or a Unix socket keeps `prefer`. An explicit
/// `sslmode` is always honoured.
#[derive(Clone, PartialEq, Eq)]
pub struct PostgresUrl(String);

impl PostgresUrl {
    /// The connection options the URL describes, with the TLS default above
    /// and the store's statement and lock timeouts.
    pub(crate) fn options(&self) -> Result<PgConnectOptions> {
        self.options_given(std::env::var_os("PGSSLMODE").is_some())
    }

    /// [`Self::options`], given whether `PGSSLMODE` is set (`env_sslmode`),
    /// so the decision can be tested without touching the environment.
    fn options_given(&self, env_sslmode: bool) -> Result<PgConnectOptions> {
        let explicit = self.names_sslmode() || env_sslmode;
        Ok(with_timeouts(with_tls_default(self.0.parse()?, explicit)))
    }

    /// Whether the URL's query sets `sslmode` (or sqlx's `ssl-mode`).
    fn names_sslmode(&self) -> bool {
        self.0.split_once('?').is_some_and(|(_, query)| {
            query.split('&').any(|pair| {
                let key = pair.split_once('=').map_or(pair, |(key, _)| key);
                matches!(key, "sslmode" | "ssl-mode")
            })
        })
    }
}

/// `options` with `sslmode=verify-full` unless the mode was given
/// (`explicit`) or the server is on this machine.
fn with_tls_default(options: PgConnectOptions, explicit: bool) -> PgConnectOptions {
    if explicit || is_local(&options) { options } else { options.ssl_mode(PgSslMode::VerifyFull) }
}

/// Whether `options` reach the server over a Unix socket or a loopback
/// address.
fn is_local(options: &PgConnectOptions) -> bool {
    let host = options.get_host();
    options.get_socket().is_some()
        || host.starts_with('/')
        || host.eq_ignore_ascii_case("localhost")
        || host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// `options` with the session's `statement_timeout` and `lock_timeout`
/// set to [`STATEMENT_TIMEOUT`] and [`LOCK_TIMEOUT`], unless the URL's
/// `options` parameter sets them already.
fn with_timeouts(options: PgConnectOptions) -> PgConnectOptions {
    let given = options.get_options().unwrap_or_default().to_owned();
    let settings = [("statement_timeout", STATEMENT_TIMEOUT), ("lock_timeout", LOCK_TIMEOUT)]
        .into_iter()
        .filter(|(name, _)| !given.contains(name))
        .map(|(name, bound)| (name, millis(bound)));
    options.options(settings)
}

/// `bound` as a Postgres setting in milliseconds, such as `5000ms`.
fn millis(bound: Duration) -> String {
    format!("{}ms", bound.as_millis())
}

/// Why a string is not a [`PostgresUrl`]. It never repeats the URL, which
/// may hold a password.
#[derive(Debug)]
#[non_exhaustive]
pub enum PostgresUrlError {
    /// The scheme is not `postgres://` or `postgresql://`.
    Scheme,
    /// sqlx does not accept the URL; the source says why.
    Invalid(sqlx::Error),
}

impl fmt::Display for PostgresUrlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Scheme => f.write_str("must be a postgres:// or postgresql:// URL"),
            Self::Invalid(_) => f.write_str("invalid Postgres URL"),
        }
    }
}

impl std::error::Error for PostgresUrlError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Scheme => None,
            Self::Invalid(e) => Some(e),
        }
    }
}

impl FromStr for PostgresUrl {
    type Err = PostgresUrlError;

    /// Parses a URL, checking its scheme and that sqlx accepts it.
    fn from_str(url: &str) -> Result<Self, Self::Err> {
        let scheme = url.split_once("://").map(|(scheme, _)| scheme);
        if !matches!(scheme, Some("postgres" | "postgresql")) {
            return Err(PostgresUrlError::Scheme);
        }
        url.parse::<PgConnectOptions>().map_err(PostgresUrlError::Invalid)?;
        Ok(Self(url.to_owned()))
    }
}

impl fmt::Debug for PostgresUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("PostgresUrl").field(&redact_url(&self.0)).finish()
    }
}

impl fmt::Display for PostgresUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&redact_url(&self.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::{assert_matches, error::Error as _};

    #[test]
    fn only_postgres_urls_parse() {
        for ok in ["postgres://u:p@db:5432/valycheck", "postgresql://db/valycheck?sslmode=require"]
        {
            assert!(ok.parse::<PostgresUrl>().is_ok(), "{ok}");
        }
        for bad in ["mysql://u:p@db/x", "sqlite://data/valycheck.db", "db:5432", ""] {
            let err = bad.parse::<PostgresUrl>().unwrap_err();
            assert_matches!(err, PostgresUrlError::Scheme, "{bad}");
            assert!(err.to_string().contains("postgres://"), "{bad}: {err}");
        }
        let err = "postgres://u:s3cret@db:notaport/x".parse::<PostgresUrl>().unwrap_err();
        assert_matches!(err, PostgresUrlError::Invalid(_));
        let cause = err.source().expect("sqlx's reason is the source").to_string();
        let shown = format!("{err}: {cause} {err:?}");
        assert!(shown.starts_with("invalid Postgres URL: ") && !cause.is_empty(), "{shown}");
        assert!(!shown.contains("s3cret"), "{shown}");
    }

    fn ssl_mode(url: &str, env_sslmode: bool) -> PgSslMode {
        let url: PostgresUrl = url.parse().unwrap();
        url.options_given(env_sslmode).unwrap().get_ssl_mode()
    }

    #[test]
    fn a_remote_server_is_verified_unless_the_url_says_otherwise() {
        assert_matches!(ssl_mode("postgres://u:p@db.example:5432/v", false), PgSslMode::VerifyFull);
        assert_matches!(
            ssl_mode("postgres://u:p@10.0.0.5/v?ssl-mode=require", false),
            PgSslMode::Require
        );
        assert_matches!(
            ssl_mode("postgres://u:p@db.example/v?sslmode=disable", false),
            PgSslMode::Disable
        );
        // `PGSSLMODE` names the mode for the whole process, for a remote
        // server too.
        assert!(!matches!(ssl_mode("postgres://u:p@db.example/v", true), PgSslMode::VerifyFull));
        assert!(!matches!(ssl_mode("postgres://u:p@10.0.0.5:5432/v", true), PgSslMode::VerifyFull));
        assert_matches!(ssl_mode("postgres://u:p@10.0.0.5:5432/v", false), PgSslMode::VerifyFull);
    }

    #[test]
    fn a_server_on_this_machine_keeps_the_sqlx_default() {
        for local in [
            "postgres://u:p@localhost/v",
            "postgres://u:p@127.0.0.1:5432/v",
            "postgres://u:p@[::1]:5432/v",
            "postgres://u:p@%2Fvar%2Frun%2Fpostgresql/v",
            "postgres:///v?host=/var/run/postgresql",
        ] {
            let url: PostgresUrl = local.parse().unwrap();
            assert!(is_local(&url.0.parse().unwrap()), "{local}");
        }
        assert!(!is_local(&"postgres://u:p@db.example/v".parse().unwrap()));
    }

    #[test]
    fn connections_carry_the_statement_and_lock_timeouts() {
        let url: PostgresUrl = "postgres://u:p@localhost/v".parse().unwrap();
        let options = url.options().unwrap();
        let set = options.get_options().unwrap_or_default();
        assert!(set.contains(&format!("statement_timeout={}", millis(STATEMENT_TIMEOUT))), "{set}");
        assert!(set.contains(&format!("lock_timeout={}", millis(LOCK_TIMEOUT))), "{set}");

        let url: PostgresUrl =
            "postgres://u:p@localhost/v?options=-c%20lock_timeout%3D1s".parse().unwrap();
        let set = url.options().unwrap().get_options().unwrap_or_default().to_owned();
        assert!(set.contains("lock_timeout=1s") && !set.contains(&millis(LOCK_TIMEOUT)), "{set}");
        assert!(set.contains("statement_timeout="), "{set}");
    }

    #[test]
    fn the_password_is_never_shown() {
        let url: PostgresUrl = "postgres://valycheck:s3cret@db/valycheck".parse().unwrap();
        let db = Database::Postgres(url.clone());
        for shown in [format!("{url:?}"), url.to_string(), db.to_string(), format!("{db:?}")] {
            assert!(!shown.contains("s3cret") && shown.contains("valycheck:***@db"), "{shown}");
        }
        assert_eq!(db.to_string(), "Postgres at postgres://valycheck:***@db/valycheck");
    }
}
