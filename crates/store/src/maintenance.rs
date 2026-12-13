//! The maintenance windows added in the web UI.

use jiff::Timestamp;

use crate::codec::{
    Columns, decode_row, int_key, json_from_db, json_to_db, time_from_db, time_to_db,
};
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
                matchers: json_from_db("matchers", &matchers)?,
                starts_at: time_from_db("starts_at", row.col("starts_at")?)?,
                ends_at: time_from_db("ends_at", row.col("ends_at")?)?,
            };
            Ok((row.col("id")?, window))
        },
    )
}

/// A window's name or times breaking a rule the `maintenance_windows`
/// checks enforce. Checked before the insert, as a violated check cannot say
/// which value it was about; the checks still refuse what slips past.
fn check_rules(window: &StoredWindow) -> Result<()> {
    if window.name.is_empty() {
        Err(Error::Invalid { what: "window name", reason: "is blank" })
    } else if window.ends_at <= window.starts_at {
        Err(Error::Invalid { what: "window end", reason: "is not after its start" })
    } else {
        Ok(())
    }
}

impl Store {
    /// Stores `window` and returns its id.
    ///
    /// # Errors
    ///
    /// [`Error::Invalid`] when the window has no name or ends at or before
    /// it starts; otherwise when the insert fails.
    pub async fn insert_window(&self, window: &StoredWindow) -> Result<i64> {
        self.bounded(async {
            check_rules(window)?;
            let matchers = json_to_db("matchers", &window.matchers)?;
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
        })
        .await
    }

    /// Every stored window with its id, the earliest starting first.
    ///
    /// # Errors
    ///
    /// When the query fails or a stored row no longer decodes.
    pub async fn windows(&self) -> Result<Vec<(i64, StoredWindow)>> {
        self.bounded(async {
            let sql = "SELECT id, name, matchers, starts_at, ends_at FROM maintenance_windows \
                   ORDER BY starts_at, id";
            with_pool!(self, pool => {
                sqlx::query(sql).fetch_all(pool).await?.iter().map(decode).collect()
            })
        })
        .await
    }

    /// Deletes the window `id`; whether there was one.
    ///
    /// # Errors
    ///
    /// When the delete fails.
    pub async fn delete_window(&self, id: i64) -> Result<bool> {
        self.bounded(async {
            let done = with_pool!(self, pool => {
                sqlx::query("DELETE FROM maintenance_windows WHERE id = $1")
                    .bind(id)
                    .execute(pool)
                    .await?
                    .rows_affected()
            });
            Ok(done > 0)
        })
        .await
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::assert_matches;

    use super::*;
    use crate::test_support::at;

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

        async fn deleted_window_ids_are_not_reused(db) {
            let store = db.fresh().await;
            store.insert_window(&window("old", 0, 100)).await.unwrap();
            let newest = store.insert_window(&window("newest", 200, 300)).await.unwrap();
            assert!(store.delete_window(newest).await.unwrap());
            let next = store.insert_window(&window("again", 400, 500)).await.unwrap();
            assert!(next > newest, "{next} reuses {newest}");
        }

        async fn a_window_ending_before_it_starts_or_without_a_name_is_refused(db) {
            let store = db.fresh().await;
            let backwards = store.insert_window(&window("backwards", 100, 100)).await;
            assert_matches!(
                backwards,
                Err(Error::Invalid { what: "window end", reason: "is not after its start" })
            );
            assert_matches!(
                store.insert_window(&window("", 0, 100)).await,
                Err(Error::Invalid { what: "window name", reason: "is blank" })
            );
        }
    }
}
