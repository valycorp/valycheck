//! The maintenance windows added in the web UI.

use jiff::Timestamp;
use sqlx::Row as _;

use crate::codec::{time_from_db, time_to_db};
use crate::{Error, Result, Store};

/// A one-off maintenance window as stored: its matchers are kept as the
/// strings they parse from, since the matcher type lives in `notify`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredWindow {
    /// What it is called.
    pub name: String,
    /// Label matchers, such as `team="db"`; none covers every monitor.
    pub matchers: Vec<String>,
    /// When it starts.
    pub starts_at: Timestamp,
    /// When it ends; after `starts_at`.
    pub ends_at: Timestamp,
}

impl Store {
    /// Stores `window` and returns its id.
    ///
    /// # Errors
    ///
    /// When the window has no name or ends before it starts, or the insert
    /// fails.
    pub async fn insert_window(&self, window: &StoredWindow) -> Result<i64> {
        let matchers =
            serde_json::to_string(&window.matchers).map_err(|e| Error::encode("matchers", e))?;
        let done = sqlx::query(
            "INSERT INTO maintenance_windows (name, matchers, starts_at, ends_at) VALUES (?, ?, ?, ?)",
        )
        .bind(&window.name)
        .bind(matchers)
        .bind(time_to_db(window.starts_at))
        .bind(time_to_db(window.ends_at))
        .execute(&self.pool)
        .await?;
        Ok(done.last_insert_rowid())
    }

    /// Every stored window with its id, the earliest starting first.
    ///
    /// # Errors
    ///
    /// When the query fails or a stored row no longer decodes.
    pub async fn windows(&self) -> Result<Vec<(i64, StoredWindow)>> {
        let rows = sqlx::query(
            "SELECT id, name, matchers, starts_at, ends_at FROM maintenance_windows \
             ORDER BY starts_at, id",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|row| -> Result<(i64, StoredWindow)> {
                let matchers: String = row.try_get("matchers")?;
                let window = StoredWindow {
                    name: row.try_get("name")?,
                    matchers: serde_json::from_str(&matchers)
                        .map_err(|e| Error::corrupt("matchers", e))?,
                    starts_at: time_from_db("starts_at", row.try_get("starts_at")?)?,
                    ends_at: time_from_db("ends_at", row.try_get("ends_at")?)?,
                };
                Ok((row.try_get("id")?, window))
            })
            .collect()
    }

    /// Deletes the window `id`; whether there was one.
    ///
    /// # Errors
    ///
    /// When the delete fails.
    pub async fn delete_window(&self, id: i64) -> Result<bool> {
        let done = sqlx::query("DELETE FROM maintenance_windows WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(done.rows_affected() > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fresh;

    fn at(secs: i64) -> Timestamp {
        Timestamp::from_second(secs.checked_add(1_800_000_000).unwrap()).unwrap()
    }

    fn window(name: &str, start: i64, end: i64) -> StoredWindow {
        StoredWindow {
            name: name.into(),
            matchers: vec![r#"team="db""#.into()],
            starts_at: at(start),
            ends_at: at(end),
        }
    }

    #[tokio::test]
    async fn windows_are_stored_listed_by_start_and_deleted() {
        let (store, _dir) = fresh().await;
        let late = store.insert_window(&window("late", 100, 200)).await.unwrap();
        let early = store.insert_window(&window("early", 0, 50)).await.unwrap();
        assert_eq!(
            store.windows().await.unwrap(),
            [(early, window("early", 0, 50)), (late, window("late", 100, 200))]
        );
        assert!(store.delete_window(early).await.unwrap());
        assert!(!store.delete_window(early).await.unwrap());
        assert_eq!(store.windows().await.unwrap(), [(late, window("late", 100, 200))]);
    }

    #[tokio::test]
    async fn a_window_ending_before_it_starts_or_without_a_name_is_refused() {
        let (store, _dir) = fresh().await;
        assert!(store.insert_window(&window("backwards", 100, 100)).await.is_err());
        assert!(store.insert_window(&window("", 0, 100)).await.is_err());
    }
}
