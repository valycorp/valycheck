//! The API token repository.
//!
//! Tokens are stored by hash: the web crate makes the token, shows it once
//! and hands the store only its SHA-256 (lowercase hex), which is also how a
//! presented token is looked up.

use std::fmt;
use std::str::FromStr;

use jiff::Timestamp;
use sqlx::{Row, sqlite::SqliteRow};

use crate::codec::{time_from_db, time_to_db};
use crate::{Error, Result, Store};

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
    /// What it may be used for; at least one.
    pub scopes: Vec<Scope>,
    /// When it was made.
    pub created_at: Timestamp,
}

impl fmt::Debug for NewToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NewToken")
            .field("name", &self.name)
            .field("hash", &"[redacted]")
            .field("scopes", &self.scopes)
            .field("created_at", &self.created_at)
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
    serde_json::to_string(&names).map_err(|e| Error::encode("scopes", e))
}

fn decode(row: &SqliteRow) -> Result<ApiToken> {
    let scopes: String = row.try_get("scopes")?;
    let names: Vec<String> =
        serde_json::from_str(&scopes).map_err(|e| Error::corrupt("scopes", e))?;
    let scopes = names
        .iter()
        .map(|name| name.parse::<Scope>())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| Error::corrupt("scopes", e))?;
    let last_used_at: Option<i64> = row.try_get("last_used_at")?;
    Ok(ApiToken {
        id: row.try_get("id")?,
        name: row.try_get("name")?,
        scopes,
        created_at: time_from_db("created_at", row.try_get("created_at")?)?,
        last_used_at: last_used_at.map(|us| time_from_db("last_used_at", us)).transpose()?,
    })
}

impl Store {
    /// Stores `token` and returns its id.
    ///
    /// # Errors
    ///
    /// When the name is blank, the hash is not 64 lowercase hex digits or
    /// is already stored, or the insert fails.
    pub async fn insert_token(&self, token: &NewToken) -> Result<i64> {
        let done = sqlx::query(
            "INSERT INTO api_tokens (name, hash, scopes, created_at) VALUES (?, ?, ?, ?)",
        )
        .bind(&token.name)
        .bind(&token.hash)
        .bind(scopes_to_db(&token.scopes)?)
        .bind(time_to_db(token.created_at))
        .execute(&self.pool)
        .await?;
        Ok(done.last_insert_rowid())
    }

    /// Every token, the newest first.
    ///
    /// # Errors
    ///
    /// When the query fails or a stored row no longer decodes.
    pub async fn tokens(&self) -> Result<Vec<ApiToken>> {
        let rows = sqlx::query(
            "SELECT id, name, scopes, created_at, last_used_at FROM api_tokens \
             ORDER BY created_at DESC, id DESC",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(decode).collect()
    }

    /// The token whose hash is `hash`, if any.
    ///
    /// # Errors
    ///
    /// When the query fails or the row no longer decodes.
    pub async fn token_by_hash(&self, hash: &str) -> Result<Option<ApiToken>> {
        let row = sqlx::query(
            "SELECT id, name, scopes, created_at, last_used_at FROM api_tokens WHERE hash = ?",
        )
        .bind(hash)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(decode).transpose()
    }

    /// Records that the token `id` authenticated a request `at`.
    ///
    /// # Errors
    ///
    /// When the update fails.
    pub async fn touch_token(&self, id: i64, at: Timestamp) -> Result<()> {
        sqlx::query("UPDATE api_tokens SET last_used_at = ? WHERE id = ?")
            .bind(time_to_db(at))
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Whether any token may be used for `scope`.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn any_token_allows(&self, scope: Scope) -> Result<bool> {
        let found: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM api_tokens, json_each(api_tokens.scopes) \
             WHERE json_each.value = ?)",
        )
        .bind(scope.as_str())
        .fetch_one(&self.pool)
        .await?;
        Ok(found)
    }

    /// Deletes the token `id`, so it no longer authenticates; whether there
    /// was one.
    ///
    /// # Errors
    ///
    /// When the delete fails.
    pub async fn delete_token(&self, id: i64) -> Result<bool> {
        let done =
            sqlx::query("DELETE FROM api_tokens WHERE id = ?").bind(id).execute(&self.pool).await?;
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

    #[tokio::test]
    async fn tokens_are_stored_listed_found_by_hash_touched_and_deleted() {
        let (store, _dir) = fresh().await;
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

        assert!(store.delete_token(prom).await.unwrap());
        assert!(!store.delete_token(prom).await.unwrap());
        assert_eq!(store.token_by_hash(&"b".repeat(64)).await.unwrap(), None);
    }

    #[tokio::test]
    async fn any_token_allows_looks_at_every_token() {
        let (store, _dir) = fresh().await;
        assert!(!store.any_token_allows(Scope::Metrics).await.unwrap());
        store.insert_token(&new("ci", 'a', &[Scope::Read], 0)).await.unwrap();
        assert!(!store.any_token_allows(Scope::Metrics).await.unwrap());
        assert!(store.any_token_allows(Scope::Read).await.unwrap());
        let prom = store.insert_token(&new("prom", 'b', &[Scope::Metrics], 0)).await.unwrap();
        assert!(store.any_token_allows(Scope::Metrics).await.unwrap());
        store.delete_token(prom).await.unwrap();
        assert!(!store.any_token_allows(Scope::Metrics).await.unwrap());
    }

    #[tokio::test]
    async fn the_table_checks_refuse_bad_tokens() {
        let (store, _dir) = fresh().await;
        assert!(store.insert_token(&new(" ", 'a', &[Scope::Read], 0)).await.is_err());
        let short = NewToken { hash: "ab".to_owned(), ..new("ci", 'a', &[Scope::Read], 0) };
        assert!(store.insert_token(&short).await.is_err());
        let upper = new("ci", 'A', &[Scope::Read], 0);
        assert!(store.insert_token(&upper).await.is_err());
        store.insert_token(&new("ci", 'a', &[Scope::Read], 0)).await.unwrap();
        assert!(store.insert_token(&new("dup", 'a', &[Scope::Read], 0)).await.is_err());
        assert_eq!(store.tokens().await.unwrap().len(), 1);
    }

    #[test]
    fn debug_hides_the_hash() {
        let shown = format!("{:?}", new("ci", 'a', &[Scope::Read], 0));
        assert!(shown.contains("ci") && !shown.contains("aaaa"), "{shown}");
    }
}
