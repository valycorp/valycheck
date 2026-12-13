//! The API token repository.
//!
//! Tokens are stored by hash: the web crate makes the token, shows it once
//! and hands the store only its SHA-256 (lowercase hex), which is also how a
//! presented token is looked up.

use std::fmt;
use std::str::FromStr;

use crate::codec::{
    Columns, blank, decode_row, int_key, json_from_db, json_to_db, time_from_db, time_to_db,
};
use crate::{Error, Result, Store, error::is_violation_of};
use jiff::Timestamp;

/// What a token may be used for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Scope {
    /// The read-only JSON API under `/api/v1/`.
    Read,
    /// The Prometheus endpoints, `/metrics` and `/metrics/monitors`.
    Metrics,
}

impl Scope {
    /// Every scope, in the order the UI lists them.
    pub const ALL: [Self; 2] = [Self::Read, Self::Metrics];

    /// The scope's name, as stored and shown.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Metrics => "metrics",
        }
    }
}

impl fmt::Display for Scope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A name that is not a scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownScope(pub String);

impl fmt::Display for UnknownScope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unknown scope `{}`", self.0)
    }
}

impl std::error::Error for UnknownScope {}

impl FromStr for Scope {
    type Err = UnknownScope;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|scope| scope.as_str() == s)
            .ok_or_else(|| UnknownScope(s.to_owned()))
    }
}

/// A token to store.
#[derive(Clone, PartialEq, Eq)]
pub struct NewToken {
    /// What the token is for, as the admin named it.
    pub name: String,
    /// The SHA-256 of the token, as 64 lowercase hex digits.
    pub hash: String,
    /// What it may be used for; at least one, which
    /// [`Store::insert_token`] checks.
    pub scopes: Vec<Scope>,
    /// When it was made.
    pub created_at: Timestamp,
}

impl fmt::Debug for NewToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { name, hash: _, scopes, created_at } = self;
        f.debug_struct("NewToken")
            .field("name", name)
            .field("hash", &"[redacted]")
            .field("scopes", scopes)
            .field("created_at", created_at)
            .finish()
    }
}

/// A stored token, without its hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiToken {
    /// Its id, which revoking names.
    pub id: i64,
    /// What it is for.
    pub name: String,
    /// What it may be used for.
    pub scopes: Vec<Scope>,
    /// When it was made.
    pub created_at: Timestamp,
    /// When it last authenticated a request; `None` before that.
    pub last_used_at: Option<Timestamp>,
}

impl ApiToken {
    /// Whether the token may be used for `scope`.
    #[must_use]
    pub fn allows(&self, scope: Scope) -> bool {
        self.scopes.contains(&scope)
    }
}

fn scopes_to_db(scopes: &[Scope]) -> Result<String> {
    let names: Vec<&str> = scopes.iter().map(|scope| scope.as_str()).collect();
    json_to_db("scopes", &names)
}

/// A token's name or hash breaking a rule the `api_tokens` checks enforce.
/// Checked before the insert, as a violated check cannot say which value it
/// was about; the checks still refuse what slips past.
fn check_rules(token: &NewToken) -> Result<()> {
    if blank(&token.name) {
        Err(Error::Invalid { what: "token name", reason: "is blank" })
    } else if !is_sha256_hex(&token.hash) {
        Err(Error::Invalid { what: "token hash", reason: "is not 64 lowercase hex digits" })
    } else {
        Ok(())
    }
}

/// Whether `hash` is 64 lowercase hex digits, the shape of a SHA-256.
fn is_sha256_hex(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// The scope names in a stored `scopes` column.
fn scope_names(scopes: &str) -> Result<Vec<String>> {
    json_from_db("scopes", scopes)
}

/// `SELECT <the columns decode reads> FROM api_tokens ` followed by `$rest`,
/// as one string literal: the column list is written once, here, beside the
/// decoder that reads the columns by name.
macro_rules! select_tokens {
    ($rest:literal) => {
        concat!("SELECT id, name, scopes, created_at, last_used_at FROM api_tokens ", $rest)
    };
}

fn decode(row: &impl Columns) -> Result<ApiToken> {
    decode_row(
        row,
        "api_tokens",
        |row| int_key(row, "id"),
        |row| {
            let names = scope_names(&row.col::<String>("scopes")?)?;
            let scopes = names
                .iter()
                .map(|name| name.parse::<Scope>())
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| Error::corrupt("scopes", e))?;
            let last_used_at: Option<i64> = row.col("last_used_at")?;
            Ok(ApiToken {
                id: row.col("id")?,
                name: row.col("name")?,
                scopes,
                created_at: time_from_db("created_at", row.col("created_at")?)?,
                last_used_at: last_used_at
                    .map(|us| time_from_db("last_used_at", us))
                    .transpose()?,
            })
        },
    )
}

impl Store {
    /// Stores `token` and returns its id.
    ///
    /// # Errors
    ///
    /// [`Error::NoScopes`] when `scopes` is empty, [`Error::Invalid`] when
    /// the name is blank or the hash is not 64 lowercase hex digits,
    /// [`Error::HashTaken`] when another token is stored with the hash;
    /// otherwise when the insert fails.
    pub async fn insert_token(&self, token: &NewToken) -> Result<i64> {
        self.bounded(async {
            if token.scopes.is_empty() {
                return Err(Error::NoScopes);
            }
            check_rules(token)?;
            let scopes = scopes_to_db(&token.scopes)?;
            let sql = "INSERT INTO api_tokens (name, hash, scopes, created_at) \
                   VALUES ($1, $2, $3, $4) RETURNING id";
            let id = with_pool!(self, pool => {
                sqlx::query_scalar(sql)
                    .bind(&token.name)
                    .bind(&token.hash)
                    .bind(&scopes)
                    .bind(time_to_db(token.created_at))
                    .fetch_one(pool)
                    .await
                    // `hash` is the column's unique constraint; Postgres names it.
                    .map_err(|e| if is_violation_of(&e, "api_tokens_hash_key", "api_tokens.hash") {
                        Error::HashTaken
                    } else {
                        e.into()
                    })?
            });
            Ok(id)
        })
        .await
    }

    /// Every token, the newest first.
    ///
    /// # Errors
    ///
    /// When the query fails or a stored row no longer decodes.
    pub async fn tokens(&self) -> Result<Vec<ApiToken>> {
        self.bounded(async {
        let sql = select_tokens!("ORDER BY created_at DESC, id DESC");
        with_pool!(self, pool => sqlx::query(sql).fetch_all(pool).await?.iter().map(decode).collect())
        }).await
    }

    /// The token whose hash is `hash`, if any.
    ///
    /// # Errors
    ///
    /// When the query fails or the row no longer decodes.
    pub async fn token_by_hash(&self, hash: &str) -> Result<Option<ApiToken>> {
        self.bounded(async {
        let sql = select_tokens!("WHERE hash = $1");
        with_pool!(self, pool => {
            sqlx::query(sql).bind(hash).fetch_optional(pool).await?.as_ref().map(decode).transpose()
        })
        }).await
    }

    /// Records that the token `id` authenticated a request `at`, unless a
    /// later use is recorded already: concurrent requests may finish out of
    /// order.
    ///
    /// # Errors
    ///
    /// When the update fails.
    pub async fn touch_token(&self, id: i64, at: Timestamp) -> Result<()> {
        self.bounded(async {
            let sql = "UPDATE api_tokens SET last_used_at = $1 \
                   WHERE id = $2 AND (last_used_at IS NULL OR last_used_at < $1)";
            with_pool!(self, pool => {
                sqlx::query(sql).bind(time_to_db(at)).bind(id).execute(pool).await?;
            });
            Ok(())
        })
        .await
    }

    /// Whether any token may be used for `scope`.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn any_token_allows(&self, scope: Scope) -> Result<bool> {
        self.bounded(async {
            // Read in Rust: the two backends take a JSON array apart differently,
            // and the table holds a handful of rows.
            let sql = "SELECT id, scopes FROM api_tokens";
            with_pool!(self, pool => {
                for row in &sqlx::query(sql).fetch_all(pool).await? {
                    let names = decode_row(row, "api_tokens", |row| int_key(row, "id"), |row| {
                        scope_names(&row.col::<String>("scopes")?)
                    })?;
                    if names.iter().any(|name| name == scope.as_str()) {
                        return Ok(true);
                    }
                }
            });
            Ok(false)
        })
        .await
    }

    /// Deletes the token `id`, so it no longer authenticates; whether there
    /// was one.
    ///
    /// # Errors
    ///
    /// When the delete fails.
    pub async fn delete_token(&self, id: i64) -> Result<bool> {
        self.bounded(async {
            let sql = "DELETE FROM api_tokens WHERE id = $1";
            let done = with_pool!(self, pool => {
                sqlx::query(sql).bind(id).execute(pool).await?.rows_affected()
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

    fn new(name: &str, digit: char, scopes: &[Scope], created: i64) -> NewToken {
        NewToken {
            name: name.to_owned(),
            hash: digit.to_string().repeat(64),
            scopes: scopes.to_vec(),
            created_at: at(created),
        }
    }

    #[test]
    fn scopes_round_trip_through_their_names() {
        for scope in Scope::ALL {
            assert_eq!(scope.as_str().parse::<Scope>(), Ok(scope));
        }
        assert_eq!("admin".parse::<Scope>(), Err(UnknownScope("admin".to_owned())));
    }

    store_tests! {
        async fn tokens_are_stored_listed_found_by_hash_touched_and_deleted(db) {
            let store = db.fresh().await;
            let ci = store.insert_token(&new("ci", 'a', &[Scope::Read], 0)).await.unwrap();
            let prom = store
                .insert_token(&new("prom", 'b', &[Scope::Metrics, Scope::Read], 10))
                .await
                .unwrap();

            let listed = store.tokens().await.unwrap();
            let names: Vec<&str> = listed.iter().map(|t| t.name.as_str()).collect();
            assert_eq!(names, ["prom", "ci"], "newest first");
            assert_eq!(listed[0].scopes, [Scope::Metrics, Scope::Read]);
            assert_eq!(listed[1].last_used_at, None);

            let found = store.token_by_hash(&"a".repeat(64)).await.unwrap().unwrap();
            assert_eq!((found.id, found.created_at), (ci, at(0)));
            assert!(found.allows(Scope::Read) && !found.allows(Scope::Metrics));
            assert_eq!(store.token_by_hash(&"c".repeat(64)).await.unwrap(), None);

            store.touch_token(ci, at(99)).await.unwrap();
            let found = store.token_by_hash(&"a".repeat(64)).await.unwrap().unwrap();
            assert_eq!(found.last_used_at, Some(at(99)));
            store.touch_token(ci, at(50)).await.unwrap();
            let found = store.token_by_hash(&"a".repeat(64)).await.unwrap().unwrap();
            assert_eq!(found.last_used_at, Some(at(99)), "an older use does not win");

            assert!(store.delete_token(prom).await.unwrap());
            assert!(!store.delete_token(prom).await.unwrap());
            assert_eq!(store.token_by_hash(&"b".repeat(64)).await.unwrap(), None);
        }

        async fn revoked_ids_are_not_reused(db) {
            let store = db.fresh().await;
            store.insert_token(&new("ci", 'a', &[Scope::Read], 0)).await.unwrap();
            let newest = store.insert_token(&new("prom", 'b', &[Scope::Read], 1)).await.unwrap();
            assert!(store.delete_token(newest).await.unwrap());
            let next = store.insert_token(&new("again", 'c', &[Scope::Read], 2)).await.unwrap();
            assert!(next > newest, "{next} reuses {newest}");
        }

        async fn any_token_allows_looks_at_every_token(db) {
            let store = db.fresh().await;
            assert!(!store.any_token_allows(Scope::Metrics).await.unwrap());
            store.insert_token(&new("ci", 'a', &[Scope::Read], 0)).await.unwrap();
            assert!(!store.any_token_allows(Scope::Metrics).await.unwrap());
            assert!(store.any_token_allows(Scope::Read).await.unwrap());
            let prom = store.insert_token(&new("prom", 'b', &[Scope::Metrics], 0)).await.unwrap();
            assert!(store.any_token_allows(Scope::Metrics).await.unwrap());
            store.delete_token(prom).await.unwrap();
            assert!(!store.any_token_allows(Scope::Metrics).await.unwrap());
        }

        async fn the_table_checks_refuse_bad_tokens(db) {
            let store = db.fresh().await;
            let blank = new(" ", 'a', &[Scope::Read], 0);
            assert_matches!(
                store.insert_token(&blank).await,
                Err(Error::Invalid { what: "token name", reason: "is blank" })
            );
            let short = NewToken { hash: "ab".to_owned(), ..new("ci", 'a', &[Scope::Read], 0) };
            assert_matches!(
                store.insert_token(&short).await,
                Err(Error::Invalid { what: "token hash", reason: "is not 64 lowercase hex digits" })
            );
            let upper = new("ci", 'A', &[Scope::Read], 0);
            assert_matches!(
                store.insert_token(&upper).await,
                Err(Error::Invalid { what: "token hash", reason: "is not 64 lowercase hex digits" })
            );
            let unscoped = new("ci", 'a', &[], 0);
            assert_matches!(store.insert_token(&unscoped).await, Err(Error::NoScopes));
            store.insert_token(&new("ci", 'a', &[Scope::Read], 0)).await.unwrap();
            let dup = new("dup", 'a', &[Scope::Read], 0);
            assert_matches!(store.insert_token(&dup).await, Err(Error::HashTaken));
            assert_eq!(store.tokens().await.unwrap().len(), 1);
        }
    }

    #[test]
    fn debug_hides_the_hash() {
        let shown = format!("{:?}", new("ci", 'a', &[Scope::Read], 0));
        assert!(shown.contains("ci") && !shown.contains("aaaa"), "{shown}");
    }
}
