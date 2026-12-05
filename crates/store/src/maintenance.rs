//! The maintenance windows added in the web UI.

use jiff::Timestamp;

use crate::codec::{Columns, decode_row, int_key, time_from_db, time_to_db};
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

fn decode(row: &impl Columns) -> Result<(i64, StoredWindow)> {
    decode_row(
        row,
        "maintenance_windows",
        |row| int_key(row, "id"),
        |row| {
            let matchers: String = row.col("matchers")?;
            let window = StoredWindow {
                name: row.col("name")?,
                matchers: serde_json::from_str(&matchers)
                    .map_err(|e| Error::corrupt("matchers", e))?,
                starts_at: time_from_db("starts_at", row.col("starts_at")?)?,
                ends_at: time_from_db("ends_at", row.col("ends_at")?)?,
            };
            Ok((row.col("id")?, window))
        },
    )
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
        let sql = "INSERT INTO maintenance_windows (name, matchers, starts_at, ends_at) \
                   VALUES ($1, $2, $3, $4) RETURNING id";
        let id = with_pool!(self, pool => {
            sqlx::query_scalar(sql)
                .bind(&window.name)
                .bind(&matchers)
                .bind(time_to_db(window.starts_at))
                .bind(time_to_db(window.ends_at))
                .fetch_one(pool)
                .await?
        });
        Ok(id)
    }

    /// Every stored window with its id, the earliest starting first.
    ///
    /// # Errors
    ///
    /// When the query fails or a stored row no longer decodes.
    pub async fn windows(&self) -> Result<Vec<(i64, StoredWindow)>> {
        let sql = "SELECT id, name, matchers, starts_at, ends_at FROM maintenance_windows \
                   ORDER BY starts_at, id";
        with_pool!(self, pool => {
            sqlx::query(sql).fetch_all(pool).await?.iter().map(decode).collect()
        })
    }

    /// Deletes the window `id`; whether there was one.
    ///
    /// # Errors
    ///
    /// When the delete fails.
    pub async fn delete_window(&self, id: i64) -> Result<bool> {
        let done = with_pool!(self, pool => {
            sqlx::query("DELETE FROM maintenance_windows WHERE id = $1")
                .bind(id)
                .execute(pool)
                .await?
                .rows_affected()
        });
        Ok(done > 0)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::test_support::{Violation, assert_violates};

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

    store_tests! {
        async fn windows_are_stored_listed_by_start_and_deleted(db) {
            let store = db.fresh().await;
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

        async fn a_window_ending_before_it_starts_or_without_a_name_is_refused(db) {
            let store = db.fresh().await;
            let backwards = store.insert_window(&window("backwards", 100, 100)).await;
            assert_violates(backwards, Violation::Check);
            assert_violates(store.insert_window(&window("", 0, 100)).await, Violation::Check);
        }
    }
}
