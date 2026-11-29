//! The admin account and the session table.

use std::fmt;

use sqlx::Row;
use tower_sessions_sqlx_store::SqliteStore;

use crate::{Result, Store};

/// The one admin account.
#[derive(Clone, PartialEq, Eq)]
pub struct Admin {
    /// The name the admin logs in with.
    pub username: String,
    /// The password as an argon2id PHC string (`$argon2id$v=19$…`).
    pub password_hash: String,
}

impl fmt::Debug for Admin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Admin")
            .field("username", &self.username)
            .field("password_hash", &"[redacted]")
            .finish()
    }
}

impl Store {
    /// The admin account, or `None` before one is set up.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn admin(&self) -> Result<Option<Admin>> {
        let row = sqlx::query("SELECT username, password_hash FROM admin WHERE id = 1")
            .fetch_optional(&self.pool)
            .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        Ok(Some(Admin {
            username: row.try_get("username")?,
            password_hash: row.try_get("password_hash")?,
        }))
    }

    /// Stores `admin` as the admin account unless one exists already; true
    /// when it was stored.
    ///
    /// # Errors
    ///
    /// When the query fails, or `admin` breaks the table's checks (an empty
    /// username, a hash that is not argon2id).
    pub async fn create_admin(&self, admin: &Admin) -> Result<bool> {
        let done = sqlx::query(
            "INSERT INTO admin (id, username, password_hash) VALUES (1, ?, ?) \
             ON CONFLICT (id) DO NOTHING",
        )
        .bind(&admin.username)
        .bind(&admin.password_hash)
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected() == 1)
    }

    /// The login session store, on this database's pool. Its table comes
    /// with the migrations.
    #[must_use]
    pub fn sessions(&self) -> SqliteStore {
        SqliteStore::new(self.pool.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::Admin;
    use crate::test_support::fresh;

    const HASH: &str = "$argon2id$v=19$m=8,t=1,p=1$c2FsdHNhbHQ$aGFzaA";

    fn admin(username: &str) -> Admin {
        Admin { username: username.to_owned(), password_hash: HASH.to_owned() }
    }

    #[tokio::test]
    async fn there_is_no_admin_at_first() {
        let (store, _dir) = fresh().await;
        assert_eq!(store.admin().await.unwrap(), None);
    }

    #[tokio::test]
    async fn the_first_admin_is_kept_and_a_second_is_refused() {
        let (store, _dir) = fresh().await;
        assert!(store.create_admin(&admin("root")).await.unwrap());
        assert!(!store.create_admin(&admin("other")).await.unwrap());
        assert_eq!(store.admin().await.unwrap(), Some(admin("root")));
    }

    #[tokio::test]
    async fn the_table_checks_refuse_bad_values() {
        let (store, _dir) = fresh().await;
        assert!(store.create_admin(&admin("  ")).await.is_err());
        let plain = Admin { password_hash: "hunter2".to_owned(), ..admin("root") };
        assert!(store.create_admin(&plain).await.is_err());
        assert_eq!(store.admin().await.unwrap(), None);
    }

    #[test]
    fn debug_hides_the_hash() {
        let shown = format!("{:?}", admin("root"));
        assert!(shown.contains("root") && !shown.contains(HASH), "{shown}");
    }
}
