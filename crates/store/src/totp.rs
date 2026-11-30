//! The admin's TOTP second factor and its one-time recovery codes.

use std::fmt;

use sqlx::Row;

use crate::{Result, Store};

/// The admin's TOTP key, as stored.
#[derive(Clone, PartialEq, Eq)]
pub struct StoredTotp {
    /// The shared key, raw bytes.
    pub secret: Vec<u8>,
    /// The newest time step a code was accepted for; codes for it or an
    /// earlier step are refused.
    pub last_step: i64,
}

impl fmt::Debug for StoredTotp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StoredTotp")
            .field("secret", &"[redacted]")
            .field("last_step", &self.last_step)
            .finish()
    }
}

impl Store {
    /// The admin's TOTP key, or `None` while the second factor is off.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn totp(&self) -> Result<Option<StoredTotp>> {
        let row = sqlx::query("SELECT secret, last_step FROM admin_totp WHERE id = 1")
            .fetch_optional(&self.pool)
            .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        Ok(Some(StoredTotp {
            secret: row.try_get("secret")?,
            last_step: row.try_get("last_step")?,
        }))
    }

    /// Turns the second factor on with `secret`, the code for `step`
    /// already used, and `recovery_hashes` as the only recovery codes.
    /// Replaces a key and codes there were.
    ///
    /// # Errors
    ///
    /// When a query fails, there is no admin, or a value breaks the tables'
    /// checks (a key under 16 bytes, a hash that is not 64 characters); then
    /// nothing changes.
    pub async fn enable_totp(
        &self,
        secret: &[u8],
        step: i64,
        recovery_hashes: &[String],
    ) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO admin_totp (id, secret, last_step) VALUES (1, ?, ?) \
             ON CONFLICT (id) DO UPDATE SET secret = excluded.secret, \
             last_step = excluded.last_step",
        )
        .bind(secret)
        .bind(step)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM totp_recovery_codes").execute(&mut *tx).await?;
        for hash in recovery_hashes {
            sqlx::query("INSERT INTO totp_recovery_codes (hash) VALUES (?)")
                .bind(hash)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Records that a code for `step` was accepted; false when a code for it
    /// or a later step already was (a replay), or the second factor is off.
    /// One statement, so two requests racing with one code cannot both pass.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn accept_totp_step(&self, step: i64) -> Result<bool> {
        let done =
            sqlx::query("UPDATE admin_totp SET last_step = ? WHERE id = 1 AND last_step < ?")
                .bind(step)
                .bind(step)
                .execute(&self.pool)
                .await?;
        Ok(done.rows_affected() == 1)
    }

    /// Uses up the recovery code hashing to `hash`; false when there is no
    /// such unused code.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn use_recovery_code(&self, hash: &str) -> Result<bool> {
        let done = sqlx::query("DELETE FROM totp_recovery_codes WHERE hash = ?")
            .bind(hash)
            .execute(&self.pool)
            .await?;
        Ok(done.rows_affected() == 1)
    }

    /// How many recovery codes are left unused.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn recovery_codes_left(&self) -> Result<u64> {
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM totp_recovery_codes")
            .fetch_one(&self.pool)
            .await?;
        Ok(u64::try_from(count).unwrap_or_default())
    }

    /// Turns the second factor off, deleting the key and every recovery
    /// code; false when it was off already.
    ///
    /// # Errors
    ///
    /// When a query fails; then nothing changes.
    pub async fn disable_totp(&self) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let done = sqlx::query("DELETE FROM admin_totp").execute(&mut *tx).await?;
        sqlx::query("DELETE FROM totp_recovery_codes").execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(done.rows_affected() == 1)
    }
}

#[cfg(test)]
mod tests {
    use super::StoredTotp;
    use crate::Admin;
    use crate::test_support::fresh;

    const SECRET: &[u8] = b"12345678901234567890";

    fn hash(c: char) -> String {
        c.to_string().repeat(64)
    }

    async fn with_admin() -> (crate::Store, tempfile::TempDir) {
        let (store, dir) = fresh().await;
        let admin = Admin {
            username: "root".to_owned(),
            password_hash: "$argon2id$v=19$m=8,t=1,p=1$c2FsdHNhbHQ$aGFzaA".to_owned(),
        };
        assert!(store.create_admin(&admin).await.unwrap());
        (store, dir)
    }

    #[tokio::test]
    async fn totp_needs_an_admin_and_a_long_enough_key() {
        let (store, _dir) = fresh().await;
        assert!(store.enable_totp(SECRET, 0, &[]).await.is_err());
        let (store, _dir) = with_admin().await;
        assert!(store.enable_totp(b"short", 0, &[]).await.is_err());
        assert!(store.enable_totp(SECRET, 0, &["abc".to_owned()]).await.is_err());
        assert_eq!(store.totp().await.unwrap(), None);
        assert_eq!(store.recovery_codes_left().await.unwrap(), 0);
    }

    #[tokio::test]
    async fn enable_accept_and_disable() {
        let (store, _dir) = with_admin().await;
        assert_eq!(store.totp().await.unwrap(), None);
        store.enable_totp(SECRET, 10, &[hash('a'), hash('b')]).await.unwrap();
        assert_eq!(
            store.totp().await.unwrap(),
            Some(StoredTotp { secret: SECRET.to_vec(), last_step: 10 })
        );
        assert_eq!(store.recovery_codes_left().await.unwrap(), 2);

        assert!(!store.accept_totp_step(10).await.unwrap(), "the confirming code's step");
        assert!(!store.accept_totp_step(9).await.unwrap());
        assert!(store.accept_totp_step(11).await.unwrap());
        assert!(!store.accept_totp_step(11).await.unwrap(), "a replay");
        assert_eq!(store.totp().await.unwrap().unwrap().last_step, 11);

        assert!(store.use_recovery_code(&hash('a')).await.unwrap());
        assert!(!store.use_recovery_code(&hash('a')).await.unwrap(), "used once only");
        assert!(!store.use_recovery_code(&hash('c')).await.unwrap());
        assert_eq!(store.recovery_codes_left().await.unwrap(), 1);

        // Enabling again replaces the key and the codes.
        store.enable_totp(SECRET, 3, &[hash('c')]).await.unwrap();
        assert_eq!(store.totp().await.unwrap().unwrap().last_step, 3);
        assert!(!store.use_recovery_code(&hash('b')).await.unwrap());

        assert!(store.disable_totp().await.unwrap());
        assert!(!store.disable_totp().await.unwrap());
        assert_eq!(store.totp().await.unwrap(), None);
        assert_eq!(store.recovery_codes_left().await.unwrap(), 0);
        assert!(!store.accept_totp_step(100).await.unwrap(), "off: nothing to accept");
    }

    #[test]
    fn debug_hides_the_secret() {
        let shown = format!("{:?}", StoredTotp { secret: SECRET.to_vec(), last_step: 1 });
        assert!(!shown.contains("49, 50") && shown.contains("redacted"), "{shown}");
    }
}
