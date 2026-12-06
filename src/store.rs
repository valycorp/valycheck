//! Opening the store, for the monitor and for the commands that work on it.
//!
//! [`open_store`] opens the store the settings name, creating it if need be;
//! [`open_existing_sqlite`] opens a SQLite database that must already exist.
//! Only [`crate::config`] is imported here, so every other module may use
//! these without a cycle.

use std::{error::Error, path::Path};

use valycheck_store::{Database, Store};

use crate::config::Settings;

/// Opens the store `settings` name, creating the data directory for a
/// SQLite file first.
///
/// # Errors
///
/// When the directory cannot be created or the store cannot be opened.
pub async fn open_store(settings: &Settings) -> Result<Store, Box<dyn Error>> {
    let database = settings.database();
    if let Database::Sqlite(_) = &database {
        let dir = &settings.data_dir;
        tokio::fs::create_dir_all(dir)
            .await
            .map_err(|e| format!("cannot create data directory {}: {e}", dir.display()))?;
    }
    Ok(Store::connect(&database).await?)
}

/// Opens the SQLite database at `path` for a command that works on an
/// existing one: the open itself fails on a missing file instead of
/// creating it, so no separate existence check can race it.
///
/// # Errors
///
/// When there is no database at `path`, `path` cannot be inspected (the
/// I/O error is named), or the store cannot be opened.
pub async fn open_existing_sqlite(path: &Path) -> Result<Store, Box<dyn Error>> {
    let opened = Store::open_existing(path).await;
    // Only explains a failed open; nothing is opened on what it finds.
    opened.map_err(|e| match path.try_exists() {
        Ok(false) => format!("no database at {}", path.display()).into(),
        Err(io) => format!("cannot look for the database {}: {io}", path.display()).into(),
        Ok(true) => e.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DB_FILE;

    #[tokio::test]
    async fn a_data_directory_that_cannot_be_created_is_named() {
        let tmp = tempfile::tempdir().unwrap();
        let not_a_dir = tmp.path().join("file");
        std::fs::write(&not_a_dir, "").unwrap();
        let data_dir = not_a_dir.join("data");
        let flag = format!("--data-dir={}", data_dir.display());
        let mut settings =
            <Settings as clap::Parser>::try_parse_from(["valycheck", &flag]).unwrap();
        settings.database_url = None;
        let err = open_store(&settings).await.unwrap_err().to_string();
        let expected = format!("cannot create data directory {}: ", data_dir.display());
        assert!(err.starts_with(&expected), "{err}");
    }

    #[tokio::test]
    async fn an_existing_database_open_creates_nothing_and_names_why_it_failed() {
        let tmp = tempfile::tempdir().unwrap();
        let missing = tmp.path().join(DB_FILE);
        let err = open_existing_sqlite(&missing).await.unwrap_err().to_string();
        assert!(err.contains("no database"), "{err}");
        assert!(!missing.exists());

        // Under a regular file the path cannot be inspected: that is said,
        // not reported as a missing database.
        let not_a_dir = tmp.path().join("file");
        std::fs::write(&not_a_dir, "").unwrap();
        let err = open_existing_sqlite(&not_a_dir.join(DB_FILE)).await.unwrap_err().to_string();
        assert!(
            err.contains("cannot look for the database") && !err.contains("no database"),
            "{err}"
        );

        Store::open(&missing).await.unwrap().close().await;
        open_existing_sqlite(&missing).await.unwrap().close().await;
    }
}
