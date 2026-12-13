use std::{fmt, io, path::PathBuf};

use valycheck_core::MonitorId;

use crate::Result;

/// What can go wrong in the store.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The database refused or failed a query.
    Db(sqlx::Error),
    /// Postgres did not answer within `within`; the connection is closed, not reused.
    NoAnswer {
        /// The bound the call waited for.
        within: std::time::Duration,
    },
    /// A migration failed.
    Migrate(sqlx::migrate::MigrateError),
    /// A stored value no longer decodes into its domain type.
    Corrupt {
        /// `None` only for a value decoded outside a row decoder.
        row: Option<CorruptRow>,
        column: &'static str,
        reason: String,
    },
    /// A value could not be encoded for storage.
    Encode {
        /// The value that failed.
        what: &'static str,
        reason: String,
    },
    /// Another monitor already has this name.
    NameTaken(String),
    /// A monitor passed as file-sourced is not.
    NotFromFile(MonitorId),
    /// A write named a monitor that is not there.
    NoMonitor(MonitorId),
    /// The backend cannot do this; the text says what to do instead.
    Unsupported(&'static str),
    /// A token to store has no scopes; it needs at least one.
    NoScopes,
    /// A token to store has the hash of one stored already.
    HashTaken,
    /// Another episode of the alert with this fingerprint is open.
    EpisodeOpen(u64),
    /// The admin's second factor was to be stored before there is an admin.
    NoAdmin,
    /// A value breaks a table check; checked first, as a violated check cannot name it.
    Invalid {
        /// The value, such as `token hash`.
        what: &'static str,
        reason: &'static str,
    },
    /// A backup could not be written to `path`.
    Backup {
        path: PathBuf,
        /// Why: it exists already, or a file operation failed.
        source: io::Error,
    },
}

/// The stored row holding a value that no longer decodes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorruptRow {
    pub table: &'static str,
    /// A SQL condition selecting the row by its key, such as `id = 'web'`.
    pub key: String,
}

impl Error {
    pub(crate) fn corrupt(column: &'static str, reason: impl fmt::Display) -> Self {
        Self::Corrupt { row: None, column, reason: reason.to_string() }
    }

    /// Names the row of a [`Error::Corrupt`] that lacks one; `key` is built lazily.
    pub(crate) fn in_row(self, table: &'static str, key: impl FnOnce() -> Result<String>) -> Self {
        match self {
            Self::Corrupt { row: None, column, reason } => {
                let key = key().unwrap_or_else(|e| format!("a key that cannot be read ({e})"));
                Self::Corrupt { row: Some(CorruptRow { table, key }), column, reason }
            }
            other => other,
        }
    }

    pub(crate) fn encode(what: &'static str, reason: impl fmt::Display) -> Self {
        Self::Encode { what, reason: reason.to_string() }
    }

    /// A foreign-key violation on a write about `monitor` means it is gone.
    pub(crate) fn monitor_gone(e: sqlx::Error, monitor: &MonitorId) -> Self {
        if is_foreign_key_violation(&e) { Self::NoMonitor(monitor.clone()) } else { e.into() }
    }
}

pub(crate) fn is_foreign_key_violation(e: &sqlx::Error) -> bool {
    e.as_database_error().is_some_and(sqlx::error::DatabaseError::is_foreign_key_violation)
}

pub(crate) fn is_unique_violation(e: &sqlx::Error) -> bool {
    e.as_database_error().is_some_and(sqlx::error::DatabaseError::is_unique_violation)
}

/// Whether `e` violates the unique constraint Postgres names `name`. SQLite
/// names none, so its message is matched for the column `sqlite` instead.
pub(crate) fn is_violation_of(e: &sqlx::Error, name: &str, sqlite: &str) -> bool {
    e.as_database_error().is_some_and(|db| {
        db.is_unique_violation() && (db.constraint() == Some(name) || db.message().contains(sqlite))
    })
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Db(e) => write!(f, "database error: {e}"),
            Self::NoAnswer { within } => {
                write!(f, "the database did not answer within {}s", within.as_secs())
            }
            Self::Migrate(e) => write!(f, "migration failed: {e}"),
            Self::Corrupt { row: None, column, reason } => {
                write!(f, "corrupt value in `{column}`: {reason}")
            }
            Self::Corrupt { row: Some(CorruptRow { table, key }), column, reason } => {
                write!(f, "corrupt value in `{table}.{column}` of the row where {key}: {reason}")
            }
            Self::Encode { what, reason } => write!(f, "cannot encode {what}: {reason}"),
            Self::NameTaken(name) => {
                write!(f, "monitor name `{name}` is already used by another monitor")
            }
            Self::NotFromFile(id) => write!(f, "monitor `{id}` is not declared in the config file"),
            Self::NoMonitor(id) => write!(f, "monitor `{id}` does not exist"),
            Self::HashTaken => f.write_str("another token is stored with this hash"),
            Self::EpisodeOpen(fingerprint) => {
                write!(f, "the alert with fingerprint {fingerprint} has an open episode already")
            }
            Self::NoAdmin => f.write_str("there is no admin account yet"),
            Self::Invalid { what, reason } => write!(f, "{what} {reason}"),
            Self::Backup { path, source } => {
                write!(f, "cannot back up to {}: {source}", path.display())
            }
            Self::Unsupported(what) => f.write_str(what),
            Self::NoScopes => f.write_str("a token needs at least one scope"),
        }
    }
}

/// Every message already includes its cause, as callers log with `{e}`; no
/// `source()`, so chain printers do not show it twice.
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

    #[test]
    fn a_corrupt_value_names_its_row_once() {
        let err = Error::corrupt("labels", "expected a map")
            .in_row("monitors", || Ok("id = 'web'".to_owned()))
            .in_row("other", || Ok("id = 'ignored'".to_owned()));
        assert_eq!(
            err.to_string(),
            "corrupt value in `monitors.labels` of the row where id = 'web': expected a map"
        );
        let other = Error::NoScopes.in_row("api_tokens", || Ok("id = 1".to_owned()));
        assert_eq!(other.to_string(), "a token needs at least one scope");
    }

    #[test]
    fn a_refusal_names_what_was_wrong_with_it() {
        let cases = [
            (Error::NoMonitor(MonitorId::new("db")), "monitor `db` does not exist"),
            (Error::HashTaken, "another token is stored with this hash"),
            (Error::EpisodeOpen(7), "the alert with fingerprint 7 has an open episode already"),
            (Error::NoAdmin, "there is no admin account yet"),
            (
                Error::Invalid { what: "token hash", reason: "is not 64 lowercase hex digits" },
                "token hash is not 64 lowercase hex digits",
            ),
        ];
        for (err, shown) in cases {
            assert_eq!(err.to_string(), shown);
        }
    }
}
