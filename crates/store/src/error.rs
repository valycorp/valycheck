use std::{fmt, io, path::PathBuf};

use valycheck_core::MonitorId;

/// What can go wrong in the store.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The database refused or failed a query.
    Db(sqlx::Error),
    /// A migration failed.
    Migrate(sqlx::migrate::MigrateError),
    /// A stored value no longer decodes into its domain type.
    Corrupt {
        /// The column that failed.
        column: &'static str,
        /// Why it failed.
        reason: String,
    },
    /// A value could not be encoded for storage.
    Encode {
        /// The value that failed.
        what: &'static str,
        /// Why it failed.
        reason: String,
    },
    /// Another monitor already has this name, which monitors cannot share:
    /// a UI monitor, for a file monitor being upserted, or any other monitor,
    /// for a monitor being inserted or renamed.
    NameTaken(String),
    /// A monitor passed as file-sourced is not.
    NotFromFile(MonitorId),
    /// The backend in use cannot do this, such as a `VACUUM INTO` backup
    /// on Postgres; the text says what to do instead.
    Unsupported(&'static str),
    /// A token to store has no scopes; it needs at least one.
    NoScopes,
    /// A backup could not be written to `path`.
    Backup {
        /// The backup file asked for.
        path: PathBuf,
        /// Why: it exists already, or a file operation failed.
        source: io::Error,
    },
}

impl Error {
    pub(crate) fn corrupt(column: &'static str, reason: impl fmt::Display) -> Self {
        Self::Corrupt { column, reason: reason.to_string() }
    }

    pub(crate) fn encode(what: &'static str, reason: impl fmt::Display) -> Self {
        Self::Encode { what, reason: reason.to_string() }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Db(e) => write!(f, "database error: {e}"),
            Self::Migrate(e) => write!(f, "migration failed: {e}"),
            Self::Corrupt { column, reason } => write!(f, "corrupt value in `{column}`: {reason}"),
            Self::Encode { what, reason } => write!(f, "cannot encode {what}: {reason}"),
            Self::NameTaken(name) => {
                write!(f, "monitor name `{name}` is already used by another monitor")
            }
            Self::NotFromFile(id) => write!(f, "monitor `{id}` is not declared in the config file"),
            Self::Backup { path, source } => {
                write!(f, "cannot back up to {}: {source}", path.display())
            }
            Self::Unsupported(what) => f.write_str(what),
            Self::NoScopes => f.write_str("a token needs at least one scope"),
        }
    }
}

/// The message of every variant already says what went wrong underneath
/// (`database error: <the sqlx error>`), as callers log store errors with
/// `{e}`; so no variant returns that cause again as its source, which would
/// make a chain printer (`anyhow`'s `{:#}`, a tracing error layer) show it
/// twice.
impl std::error::Error for Error {}

impl From<sqlx::Error> for Error {
    fn from(e: sqlx::Error) -> Self {
        Self::Db(e)
    }
}

impl From<sqlx::migrate::MigrateError> for Error {
    fn from(e: sqlx::migrate::MigrateError) -> Self {
        Self::Migrate(e)
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error as _;

    use super::*;

    #[test]
    fn a_backup_error_says_its_cause_once() {
        let err = Error::Backup {
            path: PathBuf::from("/backups/copy.db"),
            source: io::Error::new(io::ErrorKind::AlreadyExists, "file exists"),
        };
        assert_eq!(err.to_string(), "cannot back up to /backups/copy.db: file exists");
        assert!(err.source().is_none(), "the message carries the cause");
    }
}
