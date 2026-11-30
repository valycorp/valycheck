//! Which database the store lives in.

use std::{fmt, path::PathBuf, str::FromStr};

use sqlx::postgres::PgConnectOptions;
use valycheck_core::redact_url;

use crate::Result;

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
/// out comes from the `PG*` environment variables. It may hold a password, so [`fmt::Debug`] and [`fmt::Display`] show it as
/// [`redact_url`] does.
#[derive(Clone, PartialEq, Eq)]
pub struct PostgresUrl(String);

impl PostgresUrl {
    /// The connection options the URL describes.
    pub(crate) fn options(&self) -> Result<PgConnectOptions> {
        Ok(self.0.parse()?)
    }
}

impl FromStr for PostgresUrl {
    type Err = String;

    /// Parses a URL, checking its scheme and that sqlx accepts it. The error
    /// never repeats the URL.
    fn from_str(url: &str) -> Result<Self, Self::Err> {
        let scheme = url.split_once("://").map(|(scheme, _)| scheme);
        if !matches!(scheme, Some("postgres" | "postgresql")) {
            return Err("must be a postgres:// or postgresql:// URL".to_owned());
        }
        url.parse::<PgConnectOptions>().map_err(|e| format!("invalid Postgres URL: {e}"))?;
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

    #[test]
    fn only_postgres_urls_parse() {
        for ok in ["postgres://u:p@db:5432/valycheck", "postgresql://db/valycheck?sslmode=require"]
        {
            assert!(ok.parse::<PostgresUrl>().is_ok(), "{ok}");
        }
        for bad in ["mysql://u:p@db/x", "sqlite://data/valycheck.db", "db:5432", ""] {
            let err = bad.parse::<PostgresUrl>().unwrap_err();
            assert!(err.contains("postgres://"), "{bad}: {err}");
        }
        let err = "postgres://u:s3cret@db:notaport/x".parse::<PostgresUrl>().unwrap_err();
        assert!(err.starts_with("invalid Postgres URL") && !err.contains("s3cret"), "{err}");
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
