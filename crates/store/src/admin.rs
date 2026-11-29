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

    /// Makes `admin` the admin account, replacing the one there is, and
    /// deletes every login session, so nobody stays logged in on the old
    /// password.
    ///
    /// # Errors
    ///
    /// When a query fails, or `admin` breaks the table's checks (an empty
    /// username, a hash that is not argon2id); then nothing changes.
    pub async fn replace_admin(&self, admin: &Admin) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO admin (id, username, password_hash) VALUES (1, ?, ?) \
             ON CONFLICT (id) DO UPDATE SET username = excluded.username, \
             password_hash = excluded.password_hash",
        )
        .bind(&admin.username)
        .bind(&admin.password_hash)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM tower_sessions").execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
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

    async fn sessions(store: &crate::Store) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM tower_sessions")
            .fetch_one(&store.pool)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn replacing_the_admin_ends_every_session() {
        let (store, _dir) = fresh().await;
        // No admin yet: replacing creates one.
        store.replace_admin(&admin("root")).await.unwrap();
        assert_eq!(store.admin().await.unwrap(), Some(admin("root")));

        sqlx::query(
            "INSERT INTO tower_sessions (id, data, expiry_date) VALUES ('s', x'00', '9999')",
        )
        .execute(&store.pool)
        .await
        .unwrap();
        assert_eq!(sessions(&store).await, 1);
        let new = Admin {
            password_hash: "$argon2id$v=19$m=8,t=1,p=1$c2FsdHNhbHQ$b3RoZXI".to_owned(),
            ..admin("boss")
        };
        store.replace_admin(&new).await.unwrap();
        assert_eq!(store.admin().await.unwrap(), Some(new));
        assert_eq!(sessions(&store).await, 0);
    }

    #[tokio::test]
    async fn a_bad_replacement_changes_nothing() {
        let (store, _dir) = fresh().await;
        store.replace_admin(&admin("root")).await.unwrap();
        let plain = Admin { password_hash: "hunter2".to_owned(), ..admin("root") };
        assert!(store.replace_admin(&plain).await.is_err());
        assert_eq!(store.admin().await.unwrap(), Some(admin("root")));
    }

    #[test]
    fn debug_hides_the_hash() {
        let shown = format!("{:?}", admin("root"));
        assert!(shown.contains("root") && !shown.contains(HASH), "{shown}");
    }
}
