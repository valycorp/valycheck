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
    /// A file monitor's name is already used by a monitor created in the UI.
    NameTaken(String),
    /// A monitor passed as file-sourced is not.
    NotFromFile(MonitorId),
    /// The backend in use cannot do this, such as a `VACUUM INTO` backup
    /// on Postgres; the text says what to do instead.
    Unsupported(&'static str),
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
                write!(f, "monitor name `{name}` is already used by a monitor created in the UI")
            }
            Self::NotFromFile(id) => write!(f, "monitor `{id}` is not declared in the config file"),
            Self::Backup { path, source } => {
                write!(f, "cannot back up to {}: {source}", path.display())
            }
            Self::Unsupported(what) => f.write_str(what),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Db(e) => Some(e),
            Self::Migrate(e) => Some(e),
            Self::Backup { source, .. } => Some(source),
            Self::Corrupt { .. }
            | Self::Encode { .. }
            | Self::NameTaken(_)
            | Self::NotFromFile(_)
            | Self::Unsupported(_) => None,
        }
    }
}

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
