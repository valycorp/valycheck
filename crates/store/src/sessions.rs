//! The login session store over either backend.

use std::future::Future;

use async_trait::async_trait;
use tower_sessions::{
    ExpiredDeletion, SessionStore,
    session::{Id, Record},
    session_store,
};
use tower_sessions_sqlx_store::{PostgresStore, SqliteStore};

use crate::{ANSWER_WITHIN, Pool, Store};

/// The login session store on the store's database: tower-sessions' own
/// SQLite or Postgres store, whichever the store runs on. Their tables come
/// with the migrations.
#[derive(Debug, Clone)]
pub enum Sessions {
    /// Sessions in the SQLite table `tower_sessions`.
    Sqlite(SqliteStore),
    /// Sessions in the Postgres table `tower_sessions.session`.
    Postgres(PostgresStore),
}

impl Store {
    /// The login session store, on this database's pool.
    #[must_use]
    pub fn sessions(&self) -> Sessions {
        match &self.pool {
            Pool::Sqlite(pool) => Sessions::Sqlite(SqliteStore::new(pool.clone())),
            Pool::Postgres(pool) => Sessions::Postgres(PostgresStore::new(pool.clone())),
        }
    }
}

/// `call` to the Postgres session store, or a backend error when the
/// database has not answered it within [`ANSWER_WITHIN`], as for the
/// store's own calls.
async fn answered<T>(
    call: impl Future<Output = session_store::Result<T>>,
) -> session_store::Result<T> {
    tokio::time::timeout(ANSWER_WITHIN, call).await.unwrap_or_else(|_| {
        let error = crate::Error::NoAnswer { within: ANSWER_WITHIN };
        Err(session_store::Error::Backend(error.to_string()))
    })
}

#[async_trait]
impl SessionStore for Sessions {
    async fn create(&self, record: &mut Record) -> session_store::Result<()> {
        match self {
            Self::Sqlite(store) => store.create(record).await,
            Self::Postgres(store) => answered(store.create(record)).await,
        }
    }

    async fn save(&self, record: &Record) -> session_store::Result<()> {
        match self {
            Self::Sqlite(store) => store.save(record).await,
            Self::Postgres(store) => answered(store.save(record)).await,
        }
    }

    async fn load(&self, id: &Id) -> session_store::Result<Option<Record>> {
        match self {
            Self::Sqlite(store) => store.load(id).await,
            Self::Postgres(store) => answered(store.load(id)).await,
        }
    }

    async fn delete(&self, id: &Id) -> session_store::Result<()> {
        match self {
            Self::Sqlite(store) => store.delete(id).await,
            Self::Postgres(store) => answered(store.delete(id)).await,
        }
    }
}

#[async_trait]
impl ExpiredDeletion for Sessions {
    async fn delete_expired(&self) -> session_store::Result<()> {
        match self {
            Self::Sqlite(store) => store.delete_expired().await,
            Self::Postgres(store) => answered(store.delete_expired()).await,
        }
    }
}
