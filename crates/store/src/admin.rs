//! The admin account.

use std::fmt;

use crate::{
    Error, Pool, Result, Store,
    codec::{Columns, blank},
};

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
        let Self { username, password_hash: _ } = self;
        f.debug_struct("Admin")
            .field("username", username)
            .field("password_hash", &"[redacted]")
            .finish()
    }
}

/// `admin`'s username or password hash breaking a rule the `admin` checks
/// enforce. Checked before the query, as a violated check cannot say which
/// value it was about; the checks still refuse what slips past.
fn check_rules(admin: &Admin) -> Result<()> {
    if blank(&admin.username) {
        Err(Error::Invalid { what: "admin username", reason: "is blank" })
    } else if !admin.password_hash.starts_with("$argon2id$") {
        Err(Error::Invalid { what: "admin password hash", reason: "is not an argon2id PHC string" })
    } else {
        Ok(())
    }
}

impl Store {
    /// The admin account, or `None` before one is set up.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn admin(&self) -> Result<Option<Admin>> {
        self.bounded(async {
        let sql = "SELECT username, password_hash FROM admin WHERE id = 1";
        with_pool!(self, pool => {
            let Some(row) = sqlx::query(sql).fetch_optional(pool).await? else {
                return Ok(None);
            };
            Ok(Some(Admin { username: row.col("username")?, password_hash: row.col("password_hash")? }))
        })
        }).await
    }

    /// Stores `admin` as the admin account unless one exists already; true
    /// when it was stored.
    ///
    /// # Errors
    ///
    /// [`Error::Invalid`] when the username is blank or the hash is not
    /// argon2id; otherwise when the query fails.
    pub async fn create_admin(&self, admin: &Admin) -> Result<bool> {
        self.bounded(async {
            check_rules(admin)?;
            let sql = "INSERT INTO admin (id, username, password_hash) VALUES (1, $1, $2) \
                   ON CONFLICT (id) DO NOTHING";
            let done = with_pool!(self, pool => {
                sqlx::query(sql)
                    .bind(&admin.username)
                    .bind(&admin.password_hash)
                    .execute(pool)
                    .await?
                    .rows_affected()
            });
            Ok(done == 1)
        })
        .await
    }

    /// Makes `admin` the admin account, replacing the one there is, and
    /// deletes every login session, so nobody stays logged in on the old
    /// password.
    ///
    /// # Errors
    ///
    /// [`Error::Invalid`] when the username is blank or the hash is not
    /// argon2id; then nothing changes. Otherwise when a query fails.
    pub async fn replace_admin(&self, admin: &Admin) -> Result<()> {
        self.bounded(async {
            check_rules(admin)?;
            let upsert = "INSERT INTO admin (id, username, password_hash) VALUES (1, $1, $2) \
                      ON CONFLICT (id) DO UPDATE SET username = excluded.username, \
                      password_hash = excluded.password_hash";
            // Each backend's session store keeps its own table.
            let end_sessions = match &self.pool {
                Pool::Sqlite(_) => "DELETE FROM tower_sessions",
                Pool::Postgres(_) => "DELETE FROM tower_sessions.session",
            };
            with_pool!(self, pool => {
                let mut tx = pool.begin().await?;
                sqlx::query(upsert)
                    .bind(&admin.username)
                    .bind(&admin.password_hash)
                    .execute(&mut *tx)
                    .await?;
                sqlx::query(end_sessions).execute(&mut *tx).await?;
                tx.commit().await?;
            });
            Ok(())
        })
        .await
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::assert_matches;

    use tower_sessions::{
        ExpiredDeletion, SessionStore,
        cookie::time::{Duration, OffsetDateTime},
        session::{Id, Record},
    };

    use super::Admin;
    use crate::Error;

    const HASH: &str = "$argon2id$v=19$m=8,t=1,p=1$c2FsdHNhbHQ$aGFzaA";

    fn admin(username: &str) -> Admin {
        Admin { username: username.to_owned(), password_hash: HASH.to_owned() }
    }

    /// A session record expiring `after` from now.
    fn record(after: Duration) -> Record {
        Record {
            id: Id::default(),
            data: [("admin".to_owned(), true.into())].into(),
            // Whole seconds: Postgres keeps microseconds only.
            expiry_date: OffsetDateTime::now_utc()
                .replace_nanosecond(0)
                .unwrap()
                .saturating_add(after),
        }
    }

    store_tests! {
        async fn there_is_no_admin_at_first(db) {
            let store = db.fresh().await;
            assert_eq!(store.admin().await.unwrap(), None);
        }

        async fn the_first_admin_is_kept_and_a_second_is_refused(db) {
            let store = db.fresh().await;
            assert!(store.create_admin(&admin("root")).await.unwrap());
            assert!(!store.create_admin(&admin("other")).await.unwrap());
            assert_eq!(store.admin().await.unwrap(), Some(admin("root")));
        }

        async fn the_table_checks_refuse_bad_values(db) {
            let store = db.fresh().await;
            assert_matches!(
                store.create_admin(&admin("  ")).await,
                Err(Error::Invalid { what: "admin username", reason: "is blank" })
            );
            let plain = Admin { password_hash: "hunter2".to_owned(), ..admin("root") };
            assert_matches!(
                store.create_admin(&plain).await,
                Err(Error::Invalid {
                    what: "admin password hash",
                    reason: "is not an argon2id PHC string"
                })
            );
            assert_eq!(store.admin().await.unwrap(), None);
        }

        async fn sessions_round_trip_and_expire(db) {
            let store = db.fresh().await;
            let sessions = store.sessions();
            let mut live = record(Duration::hours(1));
            sessions.create(&mut live).await.unwrap();
            assert_eq!(sessions.load(&live.id).await.unwrap(), Some(live.clone()));
            let gone = record(Duration::hours(-1));
            sessions.save(&gone).await.unwrap();
            assert_eq!(sessions.load(&gone.id).await.unwrap(), None);
            sessions.delete_expired().await.unwrap();
            sessions.delete(&live.id).await.unwrap();
            assert_eq!(sessions.load(&live.id).await.unwrap(), None);
        }

        async fn replacing_the_admin_ends_every_session(db) {
            let store = db.fresh().await;
            // No admin yet: replacing creates one.
            store.replace_admin(&admin("root")).await.unwrap();
            assert_eq!(store.admin().await.unwrap(), Some(admin("root")));

            let sessions = store.sessions();
            let mut session = record(Duration::hours(1));
            sessions.create(&mut session).await.unwrap();
            assert!(sessions.load(&session.id).await.unwrap().is_some());
            let new = Admin {
                password_hash: "$argon2id$v=19$m=8,t=1,p=1$c2FsdHNhbHQ$b3RoZXI".to_owned(),
                ..admin("boss")
            };
            store.replace_admin(&new).await.unwrap();
            assert_eq!(store.admin().await.unwrap(), Some(new));
            assert_eq!(sessions.load(&session.id).await.unwrap(), None);
        }

        async fn a_bad_replacement_changes_nothing(db) {
            let store = db.fresh().await;
            store.replace_admin(&admin("root")).await.unwrap();
            let plain = Admin { password_hash: "hunter2".to_owned(), ..admin("root") };
            assert_matches!(store.replace_admin(&plain).await, Err(Error::Invalid { what: "admin password hash", .. }));
            assert_eq!(store.admin().await.unwrap(), Some(admin("root")));
        }
    }

    #[test]
    fn debug_hides_the_hash() {
        let shown = format!("{:?}", admin("root"));
        assert!(shown.contains("root") && !shown.contains(HASH), "{shown}");
    }
}
