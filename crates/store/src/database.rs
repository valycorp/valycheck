//! Which database the store lives in.

use std::{ffi::OsStr, fmt, net::IpAddr, path::PathBuf, str::FromStr, time::Duration};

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
/// Without an `sslmode` in the URL or a valid `PGSSLMODE`, a server reached
/// over the network is connected to with `sslmode=verify-full`, not sqlx's
/// `prefer` (unverified TLS that falls back to plaintext); a loopback
/// address, `localhost` or a Unix socket keeps `prefer`. Where the
/// connection goes is the `hostaddr` (from the URL or `PGHOSTADDR`) when
/// one is set, as sqlx connects there rather than to the host. An explicit
/// `sslmode` is always honoured; a `PGSSLMODE` that is not a mode, which
/// sqlx would quietly read as `prefer`, is ignored with a warning.
#[derive(Clone, PartialEq, Eq)]
pub struct PostgresUrl(String);

impl PostgresUrl {
    /// The connection options the URL describes, with the TLS default above
    /// and the store's statement and lock timeouts.
    pub(crate) fn options(&self) -> Result<PgConnectOptions> {
        let sslmode = std::env::var_os("PGSSLMODE");
        let sslmode = sslmode.as_deref().map(OsStr::to_str);
        if sslmode.is_some_and(|mode| !is_sslmode(mode)) {
            tracing::warn!(
                "PGSSLMODE is not one of disable, allow, prefer, require, verify-ca or \
                 verify-full; ignoring it"
            );
        }
        let hostaddr = std::env::var("PGHOSTADDR").ok();
        let env = Env { sslmode: sslmode.flatten(), hostaddr: hostaddr.as_deref() };
        self.options_given(env)
    }

    /// [`Self::options`], given the `PG*` variables it reads (`env`), so the
    /// decision can be tested without touching the environment.
    fn options_given(&self, env: Env<'_>) -> Result<PgConnectOptions> {
        let explicit = self.names_sslmode() || is_sslmode(env.sslmode);
        let options = self.0.parse()?;
        let local = is_local(&options, self.hostaddr().or_else(|| parse_hostaddr(env.hostaddr)));
        Ok(with_timeouts(with_tls_default(options, explicit, local)))
    }

    /// The URL's `hostaddr` parameter, the last one when it repeats, as sqlx
    /// reads it. sqlx refuses a URL whose `hostaddr` is not an IP address.
    fn hostaddr(&self) -> Option<IpAddr> {
        let url = url::Url::parse(&self.0).ok()?;
        let value = url.query_pairs().filter(|(key, _)| key == "hostaddr").last()?.1;
        value.parse().ok()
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

/// The `PG*` environment variables the TLS default depends on; `None` for
/// one that is unset or not UTF-8.
#[derive(Debug, Clone, Copy, Default)]
struct Env<'a> {
    /// `PGSSLMODE`.
    sslmode: Option<&'a str>,
    /// `PGHOSTADDR`.
    hostaddr: Option<&'a str>,
}

/// Whether `mode` is an `sslmode` sqlx takes. sqlx reads any other
/// `PGSSLMODE` (empty, mistyped, not UTF-8) as `prefer`, so it names no
/// mode, and the default must still apply.
fn is_sslmode(mode: Option<&str>) -> bool {
    mode.is_some_and(|mode| mode.parse::<PgSslMode>().is_ok())
}

/// `PGHOSTADDR` as sqlx reads it: an IP address, or nothing.
fn parse_hostaddr(env: Option<&str>) -> Option<IpAddr> {
    env.and_then(|addr| addr.parse().ok())
}

/// `options` with `sslmode=verify-full` unless the mode was given
/// (`explicit`) or the server is on this machine (`local`).
fn with_tls_default(options: PgConnectOptions, explicit: bool, local: bool) -> PgConnectOptions {
    if explicit || local { options } else { options.ssl_mode(PgSslMode::VerifyFull) }
}

/// Whether `options` reach the server over a Unix socket or a loopback
/// address. `hostaddr` is the address sqlx connects to in place of the
/// host when it is set (from the URL or `PGHOSTADDR`); over a Unix socket
/// sqlx ignores it.
fn is_local(options: &PgConnectOptions, hostaddr: Option<IpAddr>) -> bool {
    let host = options.get_host();
    if options.get_socket().is_some() || host.starts_with('/') {
        return true;
    }
    match hostaddr {
        Some(addr) => addr.is_loopback(),
        None => {
            host.eq_ignore_ascii_case("localhost")
                || host
                    .trim_start_matches('[')
                    .trim_end_matches(']')
                    .parse::<IpAddr>()
                    .is_ok_and(|ip| ip.is_loopback())
        }
    }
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

    fn ssl_mode_in(url: &str, env: Env<'_>) -> PgSslMode {
        let url: PostgresUrl = url.parse().unwrap();
        url.options_given(env).unwrap().get_ssl_mode()
    }

    /// The mode for `url`, with `PGSSLMODE` set to a valid mode when
    /// `env_sslmode` and unset otherwise, and no `PGHOSTADDR`.
    fn ssl_mode(url: &str, env_sslmode: bool) -> PgSslMode {
        let sslmode = env_sslmode.then_some("require");
        ssl_mode_in(url, Env { sslmode, hostaddr: None })
    }

    #[test]
    fn a_pgsslmode_that_is_not_a_mode_leaves_the_default_on() {
        let remote = "postgres://u:p@db.example:5432/v";
        for bad in ["", "verify_full", "verifyfull", "required", " require"] {
            let env = Env { sslmode: Some(bad), hostaddr: None };
            assert_matches!(ssl_mode_in(remote, env), PgSslMode::VerifyFull, "{bad:?}");
            assert!(!is_sslmode(Some(bad)), "{bad:?}");
        }
        // A valid one is left for sqlx to apply, which reads it from the
        // environment itself (unset here, so sqlx's `prefer` shows).
        for good in ["disable", "prefer", "require", "verify-ca", "VERIFY-FULL"] {
            let env = Env { sslmode: Some(good), hostaddr: None };
            assert!(is_sslmode(Some(good)), "{good}");
            assert!(!matches!(ssl_mode_in(remote, env), PgSslMode::VerifyFull), "{good}");
        }
        // Unset, or not UTF-8, which `options` passes as unset.
        assert!(!is_sslmode(None));
    }

    #[test]
    fn a_remote_hostaddr_is_not_local_whatever_the_host() {
        let local = |url: &str, env_hostaddr: Option<&str>| {
            let url: PostgresUrl = url.parse().unwrap();
            let options: PgConnectOptions = url.0.parse().unwrap();
            let hostaddr = url.hostaddr().or_else(|| parse_hostaddr(env_hostaddr));
            let socket = options.get_socket().is_some() || options.get_host().starts_with('/');
            (is_local(&options, hostaddr), socket)
        };
        // No host in the URL: sqlx picks a Unix socket when it finds one
        // (where it ignores hostaddr), and `localhost` otherwise.
        let (is, socket) = local("postgres:///v?hostaddr=10.0.0.5", None);
        assert_eq!(is, socket);
        assert_eq!(local("postgres://u:p@localhost/v?hostaddr=10.0.0.5", None), (false, false));
        assert_eq!(local("postgres://u:p@127.0.0.1/v?hostaddr=10.0.0.5", None), (false, false));
        assert_eq!(local("postgres://u:p@localhost/v", Some("10.0.0.5")), (false, false));
        assert_eq!(local("postgres://u:p@localhost/v?hostaddr=%3A%3A1", None), (true, false));
        assert_eq!(local("postgres://u:p@db.example/v?hostaddr=127.0.0.1", None), (true, false));
        assert_eq!(local("postgres://u:p@db.example/v", Some("::1")), (true, false));
        // The URL's hostaddr wins over the environment's, as in sqlx.
        assert_eq!(
            local("postgres://u:p@db.example/v?hostaddr=::1", Some("10.0.0.5")),
            (true, false)
        );
        assert_eq!(
            local("postgres://u:p@%2Fvar%2Frun%2Fpostgresql/v?hostaddr=10.0.0.5", None),
            (true, true)
        );
        // And the default follows: a remote hostaddr gets verify-full.
        let env = Env { sslmode: None, hostaddr: Some("10.0.0.5") };
        assert_matches!(ssl_mode_in("postgres://u:p@localhost/v", env), PgSslMode::VerifyFull);
        assert_matches!(
            ssl_mode("postgres://u:p@localhost/v?hostaddr=10.0.0.5", false),
            PgSslMode::VerifyFull
        );
        assert!(!matches!(
            ssl_mode("postgres://u:p@db.example/v?hostaddr=127.0.0.1", false),
            PgSslMode::VerifyFull
        ));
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
            assert!(is_local(&url.0.parse().unwrap(), url.hostaddr()), "{local}");
        }
        assert!(!is_local(&"postgres://u:p@db.example/v".parse().unwrap(), None));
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
