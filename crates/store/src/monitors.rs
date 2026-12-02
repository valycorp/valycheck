//! The monitor repository.

use valycheck_core::{Interval, Labels, Monitor, MonitorId, Source};

use crate::{
    Error, Result, Store,
    codec::{Columns, source_from_db, source_to_db},
};

/// A monitor's columns, encoded.
struct Encoded {
    interval: String,
    labels: String,
    check: String,
}

impl Encoded {
    fn new(monitor: &Monitor) -> Result<Self> {
        let json = |what, value: Result<String, serde_json::Error>| {
            value.map_err(|e| Error::encode(what, e))
        };
        Ok(Self {
            interval: monitor.interval.to_string(),
            labels: json("labels", serde_json::to_string(&monitor.labels))?,
            check: json("check", serde_json::to_string(&monitor.check))?,
        })
    }
}

fn decode(row: &impl Columns) -> Result<Monitor> {
    let interval: String = row.col("interval")?;
    let retries: i64 = row.col("retries")?;
    let labels: String = row.col("labels")?;
    let source: String = row.col("source")?;
    let check: String = row.col("check_json")?;
    Ok(Monitor {
        id: MonitorId::new(row.col::<String>("id")?),
        name: row.col("name")?,
        interval: interval.parse::<Interval>().map_err(|e| Error::corrupt("interval", e))?,
        retries: u8::try_from(retries).map_err(|e| Error::corrupt("retries", e))?,
        labels: serde_json::from_str::<Labels>(&labels).map_err(|e| Error::corrupt("labels", e))?,
        source: source_from_db(&source)?,
        badges: row.col("badges")?,
        check: serde_json::from_str(&check).map_err(|e| Error::corrupt("check_json", e))?,
    })
}

/// Whether `e` is a unique-constraint violation.
fn is_unique_violation(e: &sqlx::Error) -> bool {
    e.as_database_error().is_some_and(sqlx::error::DatabaseError::is_unique_violation)
}

impl Store {
    /// Adds `monitor`.
    ///
    /// # Errors
    ///
    /// When a monitor with the same id or name exists, or the query fails.
    pub async fn insert_monitor(&self, monitor: &Monitor) -> Result<()> {
        let enc = Encoded::new(monitor)?;
        let sql = "INSERT INTO monitors \
                   (id, name, interval, retries, labels, source, badges, check_json) \
                   VALUES ($1, $2, $3, $4, $5, $6, $7, $8)";
        with_pool!(self, pool => {
            sqlx::query(sql)
                .bind(monitor.id.as_str())
                .bind(&monitor.name)
                .bind(&enc.interval)
                .bind(i64::from(monitor.retries))
                .bind(&enc.labels)
                .bind(source_to_db(monitor.source))
                .bind(monitor.badges)
                .bind(&enc.check)
                .execute(pool)
                .await?;
        });
        Ok(())
    }

    /// Replaces the stored monitor that has `monitor.id`; false when there
    /// is none.
    ///
    /// # Errors
    ///
    /// When another monitor has the new name, or the query fails.
    pub async fn update_monitor(&self, monitor: &Monitor) -> Result<bool> {
        let enc = Encoded::new(monitor)?;
        let sql = "UPDATE monitors SET name = $1, interval = $2, retries = $3, labels = $4, \
                   source = $5, badges = $6, check_json = $7 WHERE id = $8";
        let done = with_pool!(self, pool => {
            sqlx::query(sql)
                .bind(&monitor.name)
                .bind(&enc.interval)
                .bind(i64::from(monitor.retries))
                .bind(&enc.labels)
                .bind(source_to_db(monitor.source))
                .bind(monitor.badges)
                .bind(&enc.check)
                .bind(monitor.id.as_str())
                .execute(pool)
                .await?
                .rows_affected()
        });
        Ok(done > 0)
    }

    /// Adds or updates a monitor declared in the config file, matched by
    /// name, which is its id. Upserting an unchanged monitor changes
    /// nothing, and an update keeps the monitor's beats and state.
    ///
    /// # Errors
    ///
    /// [`Error::NotFromFile`] when `monitor` is not file-sourced or its id
    /// is not its name, [`Error::NameTaken`] when a UI monitor has the name,
    /// or when the query fails.
    pub async fn upsert_file_monitor(&self, monitor: &Monitor) -> Result<()> {
        if monitor.source != Source::File || monitor.id.as_str() != monitor.name {
            return Err(Error::NotFromFile(monitor.id.clone()));
        }
        let enc = Encoded::new(monitor)?;
        let sql = "INSERT INTO monitors \
                   (id, name, interval, retries, labels, source, badges, check_json) \
                   VALUES ($1, $2, $3, $4, $5, 'file', $6, $7) \
                   ON CONFLICT (id) DO UPDATE SET name = excluded.name, \
                   interval = excluded.interval, retries = excluded.retries, \
                   labels = excluded.labels, badges = excluded.badges, \
                   check_json = excluded.check_json \
                   WHERE monitors.source = 'file'";
        let done = with_pool!(self, pool => {
            sqlx::query(sql)
                .bind(monitor.id.as_str())
                .bind(&monitor.name)
                .bind(&enc.interval)
                .bind(i64::from(monitor.retries))
                .bind(&enc.labels)
                .bind(monitor.badges)
                .bind(&enc.check)
                .execute(pool)
                .await
                .map(|done| done.rows_affected())
        });
        match done {
            Ok(rows) if rows > 0 => Ok(()),
            Ok(_) => Err(Error::NameTaken(monitor.name.clone())),
            Err(e) if is_unique_violation(&e) => Err(Error::NameTaken(monitor.name.clone())),
            Err(e) => Err(e.into()),
        }
    }

    /// The monitor with `id`, if any.
    ///
    /// # Errors
    ///
    /// When the query fails or the stored monitor no longer decodes.
    pub async fn monitor(&self, id: &MonitorId) -> Result<Option<Monitor>> {
        let sql = "SELECT id, name, interval, retries, labels, source, badges, check_json \
                   FROM monitors WHERE id = $1";
        with_pool!(self, pool => {
            sqlx::query(sql)
                .bind(id.as_str())
                .fetch_optional(pool)
                .await?
                .as_ref()
                .map(decode)
                .transpose()
        })
    }

    /// Every monitor, by name.
    ///
    /// # Errors
    ///
    /// When the query fails or a stored monitor no longer decodes.
    pub async fn monitors(&self) -> Result<Vec<Monitor>> {
        let sql = "SELECT id, name, interval, retries, labels, source, badges, check_json \
                   FROM monitors";
        let mut monitors = with_pool!(self, pool => {
            sqlx::query(sql).fetch_all(pool).await?.iter().map(decode).collect::<Result<Vec<_>>>()
        })?;
        // Sorted here rather than by the database, whose text order depends
        // on the backend and, on Postgres, the collation.
        monitors.sort_unstable_by(|a, b| a.name.cmp(&b.name));
        Ok(monitors)
    }

    /// Deletes the monitor with `id` together with its beats, state and
    /// rollups; false when there was none.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn delete_monitor(&self, id: &MonitorId) -> Result<bool> {
        let done = with_pool!(self, pool => {
            sqlx::query("DELETE FROM monitors WHERE id = $1")
                .bind(id.as_str())
                .execute(pool)
                .await?
                .rows_affected()
        });
        Ok(done > 0)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::{assert_matches, collections::BTreeMap};

    use valycheck_core::{Check, FollowRedirects, HttpCheck, Method, TcpCheck, TlsPolicy};

    use super::*;

    /// A file-sourced TCP monitor named `name`.
    pub fn tcp(name: &str) -> Monitor {
        Monitor {
            id: MonitorId::new(name),
            name: name.to_owned(),
            interval: "30s".parse().unwrap(),
            retries: 2,
            labels: Labels::from([("env".to_owned(), "prod".to_owned())]),
            source: Source::File,
            badges: false,
            check: Check::Tcp(TcpCheck { host: "db.internal".to_owned(), port: 5432 }),
        }
    }

    fn http_ui(id: &str, name: &str) -> Monitor {
        Monitor {
            id: MonitorId::new(id),
            name: name.to_owned(),
            interval: "1h 30m".parse().unwrap(),
            retries: 0,
            labels: Labels::new(),
            source: Source::Ui,
            badges: false,
            check: Check::Http(HttpCheck {
                url: "https://example.com".to_owned(),
                method: Method::Head,
                headers: BTreeMap::from([("Accept".to_owned(), "text/html".to_owned())]),
                timeout: "5s".parse().unwrap(),
                tls: TlsPolicy::Insecure,
                follow_redirects: FollowRedirects::AnyHost,
                assertions: vec![],
            }),
        }
    }

    store_tests! {
        async fn crud_round_trips_monitors(db) {
            let store = db.fresh().await;
            let (a, mut b) = (tcp("a"), http_ui("ui-1", "b"));
            store.insert_monitor(&b).await.unwrap();
            store.insert_monitor(&a).await.unwrap();
            assert_eq!(store.monitor(&a.id).await.unwrap(), Some(a.clone()));
            assert_eq!(store.monitors().await.unwrap(), [a.clone(), b.clone()]);

            b.name = "c".to_owned();
            b.retries = 5;
            b.badges = true;
            assert!(store.update_monitor(&b).await.unwrap());
            assert_eq!(store.monitor(&b.id).await.unwrap(), Some(b.clone()));
            assert!(!store.update_monitor(&http_ui("missing", "m")).await.unwrap());

            assert!(store.delete_monitor(&a.id).await.unwrap());
            assert!(!store.delete_monitor(&a.id).await.unwrap());
            assert_eq!(store.monitor(&a.id).await.unwrap(), None);
            assert_eq!(store.monitors().await.unwrap(), [b]);
        }

        async fn names_are_unique(db) {
            let store = db.fresh().await;
            store.insert_monitor(&tcp("a")).await.unwrap();
            let err = store.insert_monitor(&http_ui("ui-1", "a")).await.unwrap_err();
            assert_matches!(err, Error::Db(e) if is_unique_violation(&e));
        }

        async fn file_monitors_upsert_idempotently_by_name(db) {
            let store = db.fresh().await;
            let mut api = tcp("api");
            store.upsert_file_monitor(&api).await.unwrap();
            store.upsert_file_monitor(&api).await.unwrap();
            assert_eq!(store.monitors().await.unwrap(), [api.clone()]);

            api.retries = 7;
            api.badges = true;
            api.labels.insert("team".to_owned(), "core".to_owned());
            store.upsert_file_monitor(&api).await.unwrap();
            assert_eq!(store.monitors().await.unwrap(), [api]);
        }

        async fn file_upsert_rejects_ui_monitors_and_their_names(db) {
            let store = db.fresh().await;
            store.insert_monitor(&http_ui("ui-1", "web")).await.unwrap();
            let err = store.upsert_file_monitor(&tcp("web")).await.unwrap_err();
            assert_matches!(err, Error::NameTaken(name) if name == "web");

            let ui = http_ui("same", "same");
            store.insert_monitor(&ui).await.unwrap();
            let err = store.upsert_file_monitor(&tcp("same")).await.unwrap_err();
            assert_matches!(err, Error::NameTaken(_));
            assert_eq!(store.monitor(&ui.id).await.unwrap(), Some(ui.clone()));

            let err = store.upsert_file_monitor(&ui).await.unwrap_err();
            assert_matches!(err, Error::NotFromFile(_));
        }
    }
}
