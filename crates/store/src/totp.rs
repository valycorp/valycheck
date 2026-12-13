//! The admin's TOTP second factor and its one-time recovery codes.

use std::fmt;

use zeroize::Zeroizing;

use crate::{Error, Result, Store, codec::Columns, error::is_foreign_key_violation};

/// Checked first, as a violated `totp_recovery_codes` check cannot say which value failed.
fn check_codes(recovery_hashes: &[String]) -> Result<()> {
    match recovery_hashes.iter().find(|hash| hash.chars().count() != 64) {
        Some(_) => {
            Err(Error::Invalid { what: "recovery code hash", reason: "is not 64 characters" })
        }
        None => Ok(()),
    }
}

/// In one transaction: runs `$first` and, only if it changed exactly one row, replaces the
/// recovery codes with `$hashes`; whether it did. An FK violation is [`Error::NoAdmin`].
macro_rules! then_replace_recovery_codes {
    ($pool:ident, $first:expr, $hashes:expr) => {{
        let mut tx = $pool.begin().await?;
        let first = $first
            .execute(&mut *tx)
            .await
            .map_err(|e| if is_foreign_key_violation(&e) { Error::NoAdmin } else { e.into() })?;
        if first.rows_affected() == 1 {
            sqlx::query("DELETE FROM totp_recovery_codes").execute(&mut *tx).await?;
            for hash in $hashes {
                sqlx::query("INSERT INTO totp_recovery_codes (hash) VALUES ($1)")
                    .bind(hash)
                    .execute(&mut *tx)
                    .await?;
            }
            tx.commit().await?;
            true
        } else {
            tx.rollback().await?;
            false
        }
    }};
}

/// The admin's TOTP key, as stored.
#[derive(Debug)]
pub struct StoredTotp {
    pub secret: TotpKey,
    /// The newest step a code was accepted for; it and earlier steps are refused.
    pub last_step: i64,
}

/// A TOTP shared key: shown as `[redacted]`, not `Clone` (copy via
/// [`TotpKey::expose`]), and wiped from memory on drop.
pub struct TotpKey(Zeroizing<Vec<u8>>);

impl TotpKey {
    /// Wraps the key `bytes`.
    #[must_use]
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(Zeroizing::new(bytes))
    }

    /// The key's bytes.
    #[must_use]
    pub fn expose(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for TotpKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

impl Store {
    /// The admin's TOTP key, or `None` while the second factor is off.
    /// # Errors
    /// When the query fails.
    pub async fn totp(&self) -> Result<Option<StoredTotp>> {
        self.bounded(async {
            let sql = "SELECT secret, last_step FROM admin_totp WHERE id = 1";
            with_pool!(self, pool => {
                let Some(row) = sqlx::query(sql).fetch_optional(pool).await? else {
                    return Ok(None);
                };
                let secret = TotpKey::new(row.col("secret")?);
                Ok(Some(StoredTotp { secret, last_step: row.col("last_step")? }))
            })
        })
        .await
    }

    /// Turns the second factor on with `secret`, `step` used and `recovery_hashes` as the
    /// codes; false, changing nothing, when already on, so racing enrolments cannot clobber.
    /// # Errors
    /// [`Error::NoAdmin`] when there is no admin, [`Error::Invalid`] for a key under 16
    /// bytes or a hash not 64 characters. Otherwise when a query fails.
    pub async fn enable_totp(
        &self,
        secret: &[u8],
        step: i64,
        recovery_hashes: &[String],
    ) -> Result<bool> {
        self.bounded(async {
            // Checked first, as the `admin_totp` check cannot say which value failed.
            if secret.len() < 16 {
                return Err(Error::Invalid { what: "TOTP key", reason: "is under 16 bytes" });
            }
            check_codes(recovery_hashes)?;
            let enable = "INSERT INTO admin_totp (id, secret, last_step) VALUES (1, $1, $2) \
                      ON CONFLICT (id) DO NOTHING";
            let done = with_pool!(self, pool => {
                then_replace_recovery_codes!(
                    pool,
                    sqlx::query(enable).bind(secret).bind(step),
                    recovery_hashes
                )
            });
            Ok(done)
        })
        .await
    }

    /// Records an accepted code for `step` from `secret`; false on a replay or a changed key.
    /// One conditional statement, so two racing requests with one code cannot both pass.
    /// # Errors
    /// When the query fails.
    pub async fn accept_totp_step(&self, secret: &[u8], step: i64) -> Result<bool> {
        self.bounded(async {
        let sql =
            "UPDATE admin_totp SET last_step = $1 WHERE id = 1 AND secret = $2 AND last_step < $3";
        let done = with_pool!(self, pool => {
            sqlx::query(sql).bind(step).bind(secret).bind(step).execute(pool).await?.rows_affected()
        });
        Ok(done == 1)
        }).await
    }

    /// Uses up the recovery code hashing to `hash`; false when there is no such unused code.
    /// # Errors
    /// When the query fails.
    pub async fn use_recovery_code(&self, hash: &str) -> Result<bool> {
        self.bounded(async {
            let sql = "DELETE FROM totp_recovery_codes WHERE hash = $1";
            let done = with_pool!(self, pool => {
                sqlx::query(sql).bind(hash).execute(pool).await?.rows_affected()
            });
            Ok(done == 1)
        })
        .await
    }

    /// How many recovery codes are left unused.
    /// # Errors
    /// When the query fails.
    pub async fn recovery_codes_left(&self) -> Result<u64> {
        self.bounded(async {
            let sql = "SELECT count(*) FROM totp_recovery_codes";
            let count: i64 =
                with_pool!(self, pool => sqlx::query_scalar(sql).fetch_one(pool).await?);
            Ok(u64::try_from(count).unwrap_or_default())
        })
        .await
    }

    /// Replaces every recovery code if the key is still `secret`; false otherwise. The no-op
    /// update locks the key row first, so a racing disable or enrolment waits or finds no key.
    /// # Errors
    /// [`Error::Invalid`] when a hash is not 64 characters. Otherwise when a query fails.
    pub async fn replace_recovery_codes(
        &self,
        secret: &[u8],
        recovery_hashes: &[String],
    ) -> Result<bool> {
        self.bounded(async {
            check_codes(recovery_hashes)?;
            let key = "UPDATE admin_totp SET secret = secret WHERE id = 1 AND secret = $1";
            let done = with_pool!(self, pool => {
                then_replace_recovery_codes!(pool, sqlx::query(key).bind(secret), recovery_hashes)
            });
            Ok(done)
        })
        .await
    }

    /// Turns the second factor off, deleting the key and codes; false when already off.
    /// # Errors
    /// When a query fails; then nothing changes.
    pub async fn disable_totp(&self) -> Result<bool> {
        self.delete_totp(None).await
    }

    /// Turns the second factor off if its key is still `secret`; false when off or re-enrolled.
    /// # Errors
    /// When a query fails; then nothing changes.
    pub async fn disable_totp_key(&self, secret: &[u8]) -> Result<bool> {
        self.delete_totp(Some(secret)).await
    }

    /// Deletes the key (only if it is `secret` when given), then the codes only if a key
    /// was deleted: codes stored by a racing enrolment belong to its key.
    async fn delete_totp(&self, secret: Option<&[u8]>) -> Result<bool> {
        self.bounded(async {
        let done = with_pool!(self, pool => {
            let mut tx = pool.begin().await?;
            let key = match secret {
                Some(secret) => sqlx::query("DELETE FROM admin_totp WHERE secret = $1").bind(secret),
                None => sqlx::query("DELETE FROM admin_totp"),
            };
            let done = key.execute(&mut *tx).await?.rows_affected();
            if done == 1 {
                sqlx::query("DELETE FROM totp_recovery_codes").execute(&mut *tx).await?;
            }
            tx.commit().await?;
            done
        });
        Ok(done == 1)
        }).await
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::assert_matches;

    use super::{StoredTotp, TotpKey};
    use crate::test_support::{TestDb, concurrently};
    use crate::{Admin, Error, Store};

    const SECRET: &[u8] = b"12345678901234567890";

    const RACERS: usize = 8;

    fn hash(c: char) -> String {
        c.to_string().repeat(64)
    }

    fn key(i: usize) -> Vec<u8> {
        format!("racing enrolment key {i}").into_bytes()
    }

    fn codes(i: usize) -> [String; 2] {
        [format!("{i:063}a"), format!("{i:063}b")]
    }

    async fn with_admin(db: &TestDb) -> Store {
        let store = db.fresh().await;
        let admin = Admin {
            username: "root".to_owned(),
            password_hash: "$argon2id$v=19$m=8,t=1,p=1$c2FsdHNhbHQ$aGFzaA".to_owned(),
        };
        assert!(store.create_admin(&admin).await.unwrap());
        store
    }

    store_tests! {
        async fn totp_needs_an_admin_and_a_long_enough_key(db) {
            let store = db.fresh().await;
            assert_matches!(store.enable_totp(SECRET, 0, &[]).await, Err(Error::NoAdmin));
            let store = with_admin(db).await;
            assert_matches!(
                store.enable_totp(b"short", 0, &[]).await,
                Err(Error::Invalid { what: "TOTP key", reason: "is under 16 bytes" })
            );
            let bad_code = store.enable_totp(SECRET, 0, &["abc".to_owned()]).await;
            assert_matches!(
                bad_code,
                Err(Error::Invalid { what: "recovery code hash", reason: "is not 64 characters" })
            );
            assert!(store.totp().await.unwrap().is_none());
            assert_eq!(store.recovery_codes_left().await.unwrap(), 0);
        }

        async fn enable_accept_and_disable(db) {
            let store = with_admin(db).await;
            assert!(store.totp().await.unwrap().is_none());
            assert!(store.enable_totp(SECRET, 10, &[hash('a'), hash('b')]).await.unwrap());
            let stored = store.totp().await.unwrap().unwrap();
            assert_eq!((stored.secret.expose(), stored.last_step), (SECRET, 10));
            assert_eq!(store.recovery_codes_left().await.unwrap(), 2);

            assert!(!store.accept_totp_step(SECRET, 10).await.unwrap(), "the confirming code's step");
            assert!(!store.accept_totp_step(SECRET, 9).await.unwrap());
            assert!(store.accept_totp_step(SECRET, 11).await.unwrap());
            assert!(!store.accept_totp_step(SECRET, 11).await.unwrap(), "a replay");
            assert_eq!(store.totp().await.unwrap().unwrap().last_step, 11);

            assert!(store.use_recovery_code(&hash('a')).await.unwrap());
            assert!(!store.use_recovery_code(&hash('a')).await.unwrap(), "used once only");
            assert!(!store.use_recovery_code(&hash('c')).await.unwrap());
            assert_eq!(store.recovery_codes_left().await.unwrap(), 1);

            assert!(!store.enable_totp(b"another key, 20 byte", 3, &[hash('c')]).await.unwrap());
            assert_eq!(store.totp().await.unwrap().unwrap().last_step, 11);
            assert_eq!(store.recovery_codes_left().await.unwrap(), 1);
            assert!(!store.accept_totp_step(b"another key, 20 byte", 12).await.unwrap());

            assert!(!store.disable_totp_key(b"another key, 20 byte").await.unwrap(), "not its key");
            assert!(store.totp().await.unwrap().is_some());
            assert_eq!(store.recovery_codes_left().await.unwrap(), 1);
            assert!(store.disable_totp_key(SECRET).await.unwrap());
            assert!(!store.disable_totp().await.unwrap());
            assert!(store.totp().await.unwrap().is_none());
            assert_eq!(store.recovery_codes_left().await.unwrap(), 0);

            with_pool!(store, pool => {
                sqlx::query("INSERT INTO totp_recovery_codes (hash) VALUES ($1)")
                    .bind(hash('d'))
                    .execute(pool)
                    .await
                    .unwrap();
            });
            assert!(!store.disable_totp().await.unwrap());
            assert_eq!(store.recovery_codes_left().await.unwrap(), 1);
            assert!(store.enable_totp(SECRET, 1, &[]).await.unwrap());
            assert!(store.disable_totp().await.unwrap());
            assert_eq!(store.recovery_codes_left().await.unwrap(), 0);
            assert!(!store.accept_totp_step(SECRET, 100).await.unwrap(), "off: nothing to accept");
        }

        async fn racing_codes_for_one_step_are_accepted_once(db) {
            let store = with_admin(db).await;
            assert!(store.enable_totp(SECRET, 10, &[]).await.unwrap());
            let accepted = concurrently(RACERS, |_| {
                let store = store.clone();
                async move { store.accept_totp_step(SECRET, 11).await.unwrap() }
            })
            .await;
            assert_eq!(accepted.iter().filter(|&&ok| ok).count(), 1, "{accepted:?}");
            assert_eq!(store.totp().await.unwrap().unwrap().last_step, 11);
        }

        async fn racing_enrolments_leave_one_key_with_its_own_codes(db) {
            let store = with_admin(db).await;
            let enrolled = concurrently(RACERS, |i| {
                let store = store.clone();
                async move { store.enable_totp(&key(i), 0, &codes(i)).await.unwrap() }
            })
            .await;
            let winners: Vec<usize> = (0..RACERS).filter(|&i| enrolled[i]).collect();
            let [winner] = winners[..] else { panic!("one enrolment wins: {enrolled:?}") };
            assert_eq!(store.totp().await.unwrap().unwrap().secret.expose(), key(winner));
            assert_eq!(store.recovery_codes_left().await.unwrap(), 2);
            for code in codes(winner) {
                assert!(store.use_recovery_code(&code).await.unwrap(), "the winner's codes are stored");
            }
        }

        async fn replace_recovery_codes_for_the_checked_key_only(db) {
            let store = with_admin(db).await;
            assert!(!store.replace_recovery_codes(SECRET, &[hash('a')]).await.unwrap(), "off");
            assert_eq!(store.recovery_codes_left().await.unwrap(), 0);
            assert!(store.enable_totp(SECRET, 0, &[hash('a'), hash('b')]).await.unwrap());

            let other = b"another key, 20 byte";
            assert!(!store.replace_recovery_codes(other, &[hash('c')]).await.unwrap(), "not its key");
            assert_eq!(store.recovery_codes_left().await.unwrap(), 2);
            assert!(!store.use_recovery_code(&hash('c')).await.unwrap());

            assert!(store.replace_recovery_codes(SECRET, &[hash('c'), hash('d'), hash('e')]).await.unwrap());
            assert_eq!(store.recovery_codes_left().await.unwrap(), 3);
            assert!(!store.use_recovery_code(&hash('a')).await.unwrap(), "old codes are gone");
            assert!(!store.use_recovery_code(&hash('b')).await.unwrap());
            assert!(store.use_recovery_code(&hash('c')).await.unwrap(), "new codes work");
            let short = store.replace_recovery_codes(SECRET, &["short".to_owned()]).await;
            assert_matches!(
                short,
                Err(Error::Invalid { what: "recovery code hash", reason: "is not 64 characters" })
            );
            assert_eq!(store.recovery_codes_left().await.unwrap(), 2, "a failed replace changes nothing");
            assert_eq!(store.totp().await.unwrap().unwrap().secret.expose(), SECRET);
        }
    }

    #[test]
    fn debug_hides_the_secret() {
        let shown =
            format!("{:?}", StoredTotp { secret: TotpKey::new(SECRET.to_vec()), last_step: 1 });
        assert!(!shown.contains("49, 50") && shown.contains("redacted"), "{shown}");
    }
}
