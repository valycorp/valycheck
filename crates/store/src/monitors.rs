//! The monitor repository.

use valycheck_core::{
    Check, Interval, JsonPointer, Labels, Monitor, MonitorId, MonitorParts, Source,
};

use crate::{
    Error, Result, Store,
    codec::{
        Columns, decode_row, json_from_db, json_to_db, source_from_db, source_to_db, text_key,
    },
    error::{is_unique_violation, is_violation_of},
};

/// `SELECT <the columns decode reads> FROM monitors`, followed by ` $rest`
/// when given, as one string literal: the column list is written once, here,
/// beside the decoder that reads the columns by name.
macro_rules! select_monitors {
    () => {
        "SELECT id, name, interval, retries, labels, source, badges, check_json FROM monitors"
    };
    ($rest:literal) => {
        concat!(select_monitors!(), " ", $rest)
    };
}

/// A monitor's columns, encoded.
struct Encoded {
    interval: String,
    labels: String,
    check: String,
}

impl Encoded {
    fn new(monitor: &Monitor) -> Result<Self> {
        Ok(Self {
            interval: monitor.interval().to_string(),
            labels: json_to_db("labels", monitor.labels())?,
            check: json_to_db("check", &monitor.check)?,
        })
    }
}

/// A stored monitor that does not decode, as [`Store::unloadable_monitors`]
/// lists it.
#[derive(Debug)]
pub struct UnloadableMonitor {
    /// Its id; `None` only when the id itself cannot be read.
    pub id: Option<MonitorId>,
    /// Why it does not decode: an [`Error::Corrupt`] naming its row.
    pub error: Error,
}

fn decode(row: &impl Columns) -> Result<Monitor> {
    decode_row(
        row,
        "monitors",
        |row| text_key(row, "id"),
        |row| {
            let interval: String = row.col("interval")?;
            let retries: i64 = row.col("retries")?;
            let labels: String = row.col("labels")?;
            let source: String = row.col("source")?;
            let check: String = row.col("check_json")?;
            let parts = MonitorParts {
                id: MonitorId::new(row.col::<String>("id")?),
                name: row.col("name")?,
                interval: interval
                    .parse::<Interval>()
                    .map_err(|e| Error::corrupt("interval", e))?,
                retries: u8::try_from(retries).map_err(|e| Error::corrupt("retries", e))?,
                labels: json_from_db::<Labels>("labels", &labels)?,
                source: source_from_db(&source)?,
                badges: row.col("badges")?,
                check: json_from_db("check_json", &check)?,
            };
            // A row written by hand, restored or saved by an older version
            // can break the rules the web form and the config file enforce.
            Monitor::new(parts).map_err(|rule| Error::corrupt("monitors", rule))
        },
    )
}

/// The stored `check_json` `json`, repaired and encoded again, when it no
/// longer parses only because of a JSON pointer saved before pointers were
/// validated, when the web form took any text (`status` for `/status`);
/// `None` for a check that parses, or that the repair does not fix.
fn repaired_check(json: &str) -> Option<String> {
    if serde_json::from_str::<Check>(json).is_ok() {
        return None;
    }
    let mut value: serde_json::Value = serde_json::from_str(json).ok()?;
    if !repair_legacy_pointers(&mut value) {
        return None;
    }
    let check: Check = serde_json::from_value(value).ok()?;
    serde_json::to_string(&check).ok()
}

/// Rewrites each pointer of an HTTP check's `json_pointer` assertions (its
/// `assert` list) that
/// no longer parses; whether any was rewritten. Only HTTP checks have
/// assertions, and only the `pointer` field is touched: the compared
/// `value` is arbitrary JSON.
fn repair_legacy_pointers(check: &mut serde_json::Value) -> bool {
    let Some(assertions) = check.pointer_mut("/http/assert").and_then(|a| a.as_array_mut()) else {
        return false;
    };
    let mut repaired = false;
    for assertion in assertions {
        let Some(serde_json::Value::String(pointer)) =
            assertion.pointer_mut("/json_pointer/pointer")
        else {
            continue;
        };
        if pointer.parse::<JsonPointer>().is_err() {
            *pointer = JsonPointer::from_legacy(pointer).to_string();
            repaired = true;
        }
    }
    repaired
}

/// Whether `e` is a unique-constraint violation on `monitors.name` rather
/// than on the id: Postgres names the constraint (`monitors_name_key`, the
/// default name of the column's `UNIQUE`), SQLite only its message
/// (`UNIQUE constraint failed: monitors.name`).
fn is_name_violation(e: &sqlx::Error) -> bool {
    is_violation_of(e, "monitors_name_key", "monitors.name")
}

/// `e` as [`Error::NameTaken`] when it is a unique violation on the name of
/// `monitor`.
fn name_taken(monitor: &Monitor, e: sqlx::Error) -> Error {
    if is_name_violation(&e) { Error::NameTaken(monitor.name().to_owned()) } else { e.into() }
}

impl Store {
    /// Rewrites every stored check whose JSON pointer assertions were saved
    /// before pointers were validated with [`JsonPointer::from_legacy`];
    /// how many monitors were rewritten. A check that does not parse for any
    /// other reason is left as it is, and loading it reports it corrupt.
    ///
    /// # Errors
    ///
    /// When a query fails.
    pub(crate) async fn rewrite_legacy_pointers(&self) -> Result<usize> {
        self.bounded(async {
        let rows: Vec<(String, String)> = with_pool!(self, pool => {
            sqlx::query_as("SELECT id, check_json FROM monitors").fetch_all(pool).await?
        });
        let mut rewritten = 0_usize;
        for (id, json) in rows {
            let Some(repaired) = repaired_check(&json) else { continue };
            // Only the text read above is replaced, so a concurrent save wins.
            let done = with_pool!(self, pool => {
                sqlx::query("UPDATE monitors SET check_json = $1 WHERE id = $2 AND check_json = $3")
                    .bind(&repaired)
                    .bind(&id)
                    .bind(&json)
                    .execute(pool)
                    .await?
                    .rows_affected()
            });
            if done > 0 {
                rewritten = rewritten.saturating_add(1);
            }
        }
        Ok(rewritten)
        }).await
    }

    /// Adds `monitor`.
    ///
    /// # Errors
    ///
    /// [`Error::NameTaken`] when another monitor has the name; otherwise when
    /// a monitor with the same id exists, or the query fails.
    pub async fn insert_monitor(&self, monitor: &Monitor) -> Result<()> {
        self.bounded(async {
            let enc = Encoded::new(monitor)?;
            let sql = "INSERT INTO monitors \
                   (id, name, interval, retries, labels, source, badges, check_json) \
                   VALUES ($1, $2, $3, $4, $5, $6, $7, $8)";
            with_pool!(self, pool => {
                sqlx::query(sql)
                    .bind(monitor.id.as_str())
                    .bind(monitor.name())
                    .bind(&enc.interval)
                    .bind(i64::from(monitor.retries))
                    .bind(&enc.labels)
                    .bind(source_to_db(monitor.source))
                    .bind(monitor.badges)
                    .bind(&enc.check)
                    .execute(pool)
                    .await
                    .map_err(|e| name_taken(monitor, e))?;
            });
            Ok(())
        })
        .await
    }

    /// Replaces the stored monitor that has `monitor.id`; false when there
    /// is none.
    ///
    /// # Errors
    ///
    /// [`Error::NameTaken`] when another monitor has the new name, or when
    /// the query fails.
    pub async fn update_monitor(&self, monitor: &Monitor) -> Result<bool> {
        self.bounded(async {
            let enc = Encoded::new(monitor)?;
            let sql = "UPDATE monitors SET name = $1, interval = $2, retries = $3, labels = $4, \
                   source = $5, badges = $6, check_json = $7 WHERE id = $8";
            let done = with_pool!(self, pool => {
                sqlx::query(sql)
                    .bind(monitor.name())
                    .bind(&enc.interval)
                    .bind(i64::from(monitor.retries))
                    .bind(&enc.labels)
                    .bind(source_to_db(monitor.source))
                    .bind(monitor.badges)
                    .bind(&enc.check)
                    .bind(monitor.id.as_str())
                    .execute(pool)
                    .await
                    .map_err(|e| name_taken(monitor, e))?
                    .rows_affected()
            });
            Ok(done > 0)
        })
        .await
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
        self.bounded(async {
            if monitor.source != Source::File || monitor.id.as_str() != monitor.name() {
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
                    .bind(monitor.name())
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
                Ok(_) => Err(Error::NameTaken(monitor.name().to_owned())),
                Err(e) if is_unique_violation(&e) => {
                    Err(Error::NameTaken(monitor.name().to_owned()))
                }
                Err(e) => Err(e.into()),
            }
        })
        .await
    }

    /// The monitor with `id`, if any.
    ///
    /// # Errors
    ///
    /// When the query fails or the stored monitor no longer decodes.
    pub async fn monitor(&self, id: &MonitorId) -> Result<Option<Monitor>> {
        self.bounded(async {
            let sql = select_monitors!("WHERE id = $1");
            with_pool!(self, pool => {
                sqlx::query(sql)
                    .bind(id.as_str())
                    .fetch_optional(pool)
                    .await?
                    .as_ref()
                    .map(decode)
                    .transpose()
            })
        })
        .await
    }

    /// Whether the stored monitor with `id` comes from the config file,
    /// read from its `source` column alone, so it answers for a monitor
    /// that no longer decodes too; `None` when there is none.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn monitor_from_file(&self, id: &MonitorId) -> Result<Option<bool>> {
        self.bounded(async {
            let source: Option<String> = with_pool!(self, pool => {
                sqlx::query_scalar("SELECT source FROM monitors WHERE id = $1")
                    .bind(id.as_str())
                    .fetch_optional(pool)
                    .await?
            });
            Ok(source.map(|source| source == source_to_db(Source::File)))
        })
        .await
    }

    /// Every monitor that decodes, by name. A stored row that does not
    /// (written by hand, restored, or saved by an older version under looser
    /// rules) is logged with its row key and left out, so one bad row does
    /// not take every other monitor down with it. [`Self::monitor`] still
    /// reports it, [`Self::unloadable_monitors`] lists it for the monitor
    /// list to show, and a file monitor's row is rewritten from the config
    /// at the next sync.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn monitors(&self) -> Result<Vec<Monitor>> {
        let (monitors, skipped) = self.decoded_monitors().await?;
        for skipped in skipped {
            tracing::error!(error = %skipped.error, "skipping a stored monitor that does not decode");
        }
        Ok(monitors)
    }

    /// Each stored monitor that does not decode, and so is left out of
    /// [`Self::monitors`] and does not run: such as a UI monitor an older
    /// version stored with a header name holding a space, which the rules
    /// refuse now. Each error names its row and the rule it breaks, never a
    /// header's value.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn unloadable_monitors(&self) -> Result<Vec<UnloadableMonitor>> {
        Ok(self.decoded_monitors().await?.1)
    }

    /// Every monitor that decodes, by name, and each row that does not.
    async fn decoded_monitors(&self) -> Result<(Vec<Monitor>, Vec<UnloadableMonitor>)> {
        self.bounded(async {
            let sql = select_monitors!();
            // A row that does not decode keeps its id, when that much reads,
            // so it can still be deleted by id.
            let decoded: Vec<Result<Monitor, UnloadableMonitor>> = with_pool!(self, pool => {
                sqlx::query(sql)
                    .fetch_all(pool)
                    .await?
                    .iter()
                    .map(|row| {
                        decode(row).map_err(|error| UnloadableMonitor {
                            id: row.col::<String>("id").ok().map(MonitorId::new),
                            error,
                        })
                    })
                    .collect()
            });
            let (mut monitors, mut skipped) = (Vec::new(), Vec::new());
            for monitor in decoded {
                match monitor {
                    Ok(monitor) => monitors.push(monitor),
                    Err(unloadable @ UnloadableMonitor { error: Error::Corrupt { .. }, .. }) => {
                        skipped.push(unloadable);
                    }
                    Err(UnloadableMonitor { error, .. }) => return Err(error),
                }
            }
            // Sorted here rather than by the database, whose text order depends
            // on the backend and, on Postgres, the collation.
            monitors.sort_unstable_by(|a, b| a.name().cmp(b.name()));
            Ok((monitors, skipped))
        })
        .await
    }

    /// Deletes the monitor with `id` together with its beats, state and
    /// rollups; false when there was none.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn delete_monitor(&self, id: &MonitorId) -> Result<bool> {
        self.bounded(async {
            let done = with_pool!(self, pool => {
                sqlx::query("DELETE FROM monitors WHERE id = $1")
                    .bind(id.as_str())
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
    use std::{assert_matches, collections::BTreeMap};

    use valycheck_core::{Assertion, Cmp, FollowRedirects, HttpCheck, Method, TcpCheck, TlsPolicy};

    use super::*;

    /// A file-sourced TCP monitor named `name`.
    pub fn tcp(name: &str) -> Monitor {
        Monitor::new(MonitorParts {
            id: MonitorId::new(name),
            name: name.to_owned(),
            interval: "30s".parse().unwrap(),
            retries: 2,
            labels: Labels::from([("env".to_owned(), "prod".to_owned())]),
            source: Source::File,
            badges: false,
            check: Check::Tcp(TcpCheck { host: "db.internal".parse().unwrap(), port: 5432 }),
        })
        .unwrap()
    }

    fn http_ui(id: &str, name: &str) -> Monitor {
        Monitor::new(MonitorParts {
            id: MonitorId::new(id),
            name: name.to_owned(),
            interval: "1h 30m".parse().unwrap(),
            retries: 0,
            labels: Labels::new(),
            source: Source::Ui,
            badges: false,
            check: Check::Http({
                let mut http = HttpCheck::new("https://example.com".to_owned()).unwrap();
                http.method = Method::Head;
                http.set_headers(BTreeMap::from([("Accept".to_owned(), "text/html".to_owned())]))
                    .unwrap();
                http.timeout = "5s".parse().unwrap();
                http.tls = TlsPolicy::Insecure;
                http.follow_redirects = FollowRedirects::AnyHost;
                http
            }),
        })
        .unwrap()
    }

    /// An HTTP monitor with JSON pointer assertions, and its `check_json`
    /// as the web form stored it before pointers were validated: `status`
    /// for `/status` and `/a~b` for `/a~0b`.
    fn legacy_pointers() -> (Monitor, String) {
        let assertions = vec![
            Assertion::Status("2xx".parse().unwrap()),
            Assertion::JsonPointer {
                pointer: "/status".parse().unwrap(),
                op: Cmp::Eq,
                value: serde_json::json!({"pointer": "kept"}),
            },
            Assertion::JsonPointer {
                pointer: "/a~0b".parse().unwrap(),
                op: Cmp::Ne,
                value: serde_json::json!(0),
            },
        ];
        let mut monitor = http_ui("ui-1", "legacy");
        let mut http = HttpCheck::new("https://example.com/health".to_owned()).unwrap();
        http.timeout = "5s".parse().unwrap();
        http.assertions = assertions;
        monitor.check = Check::Http(http);
        let stored = serde_json::to_string(&monitor.check)
            .unwrap()
            .replace(r#""pointer":"/status""#, r#""pointer":"status""#)
            .replace(r#""pointer":"/a~0b""#, r#""pointer":"/a~b""#);
        assert!(stored.contains(r#""pointer":"status""#), "{stored}");
        assert!(stored.contains(r#""pointer":"/a~b""#), "{stored}");
        (monitor, stored)
    }

    /// Overwrites the stored `check_json` of the monitor `id`.
    async fn set_check_json(store: &Store, id: &MonitorId, json: &str) {
        with_pool!(store, pool => {
            sqlx::query("UPDATE monitors SET check_json = $1 WHERE id = $2")
                .bind(json)
                .bind(id.as_str())
                .execute(pool)
                .await
                .unwrap();
        });
    }

    store_tests! {
        async fn crud_round_trips_monitors(db) {
            let store = db.fresh().await;
            let (a, mut b) = (tcp("a"), http_ui("ui-1", "b"));
            store.insert_monitor(&b).await.unwrap();
            store.insert_monitor(&a).await.unwrap();
            assert_eq!(store.monitor(&a.id).await.unwrap(), Some(a.clone()));
            assert_eq!(store.monitors().await.unwrap(), [a.clone(), b.clone()]);

            let mut parts = b.into_parts();
            parts.name = "c".to_owned();
            parts.retries = 5;
            parts.badges = true;
            b = Monitor::new(parts).unwrap();
            assert!(store.update_monitor(&b).await.unwrap());
            assert_eq!(store.monitor(&b.id).await.unwrap(), Some(b.clone()));
            assert!(!store.update_monitor(&http_ui("missing", "m")).await.unwrap());

            assert!(store.delete_monitor(&a.id).await.unwrap());
            assert!(!store.delete_monitor(&a.id).await.unwrap());
            assert_eq!(store.monitor(&a.id).await.unwrap(), None);
            assert_eq!(store.monitors().await.unwrap(), [b]);
        }

        async fn legacy_json_pointers_are_rewritten_once(db) {
            let store = db.fresh().await;
            let (legacy, stored) = legacy_pointers();
            store.insert_monitor(&legacy).await.unwrap();
            store.insert_monitor(&tcp("other")).await.unwrap();
            set_check_json(&store, &legacy.id, &stored).await;

            // Loading does not repair: only the rewrite does, once.
            let err = store.monitor(&legacy.id).await.unwrap_err();
            assert_matches!(err, Error::Corrupt { column: "check_json", .. });
            assert_eq!(store.rewrite_legacy_pointers().await.unwrap(), 1);
            assert_eq!(store.rewrite_legacy_pointers().await.unwrap(), 0);
            let rewritten: String = with_pool!(store, pool => {
                sqlx::query_scalar("SELECT check_json FROM monitors WHERE id = $1")
                    .bind(legacy.id.as_str())
                    .fetch_one(pool)
                    .await
                    .unwrap()
            });
            assert_eq!(rewritten, serde_json::to_string(&legacy.check).unwrap());
            assert_eq!(store.monitors().await.unwrap(), [legacy, tcp("other")]);
        }

        async fn opening_the_store_rewrites_legacy_json_pointers(db) {
            let store = db.fresh().await;
            let (legacy, stored) = legacy_pointers();
            store.insert_monitor(&legacy).await.unwrap();
            set_check_json(&store, &legacy.id, &stored).await;
            store.close().await;

            let store = db.reopen().await;
            assert_eq!(store.monitor(&legacy.id).await.unwrap(), Some(legacy));
        }

        async fn a_check_that_is_not_a_legacy_pointer_is_still_corrupt(db) {
            let store = db.fresh().await;
            let monitor = tcp("a");
            store.insert_monitor(&monitor).await.unwrap();
            set_check_json(&store, &monitor.id, r#"{"tcp":{"host":"db","port":"not a port"}}"#).await;
            assert_eq!(store.rewrite_legacy_pointers().await.unwrap(), 0);
            let err = store.monitor(&monitor.id).await.unwrap_err();
            assert_matches!(err, Error::Corrupt { column: "check_json", .. });
        }

        async fn a_corrupt_monitor_is_left_out_of_the_list_and_named(db) {
            let store = db.fresh().await;
            let fine = tcp("fine");
            store.insert_monitor(&fine).await.unwrap();
            let broken = tcp("it's-broken");
            store.insert_monitor(&broken).await.unwrap();
            set_check_json(&store, &broken.id, r#"{"carrier-pigeon":{}}"#).await;

            assert_eq!(store.monitors().await.unwrap(), std::slice::from_ref(&fine));
            let (monitors, skipped) = store.decoded_monitors().await.unwrap();
            assert_eq!(monitors, [fine]);
            let [UnloadableMonitor { id, error: err }] = skipped.as_slice() else {
                panic!("not one skipped row: {skipped:?}")
            };
            assert_eq!(id.as_ref(), Some(&broken.id));
            let Error::Corrupt { row: Some(row), column, .. } = err else {
                panic!("not a corrupt row: {err}");
            };
            assert_eq!(
                (row.table, row.key.as_str(), *column),
                ("monitors", "id = 'it''s-broken'", "check_json")
            );
            assert!(err.to_string().contains("of the row where id = 'it''s-broken'"), "{err}");
        }

        async fn a_legacy_header_name_with_a_space_is_listed_as_unloadable(db) {
            let store = db.fresh().await;
            let legacy = http_ui("ui-1", "legacy");
            store.insert_monitor(&legacy).await.unwrap();
            store.insert_monitor(&tcp("fine")).await.unwrap();
            // The web form only trimmed header names, so an older version
            // could store one with a space inside, which the rules refuse now.
            let stored = serde_json::to_string(&legacy.check)
                .unwrap()
                .replace(r#""Accept""#, r#""Accept Language""#);
            assert!(stored.contains(r#""Accept Language""#), "{stored}");
            set_check_json(&store, &legacy.id, &stored).await;
            assert_eq!(store.rewrite_legacy_pointers().await.unwrap(), 0);

            assert_eq!(store.monitors().await.unwrap(), [tcp("fine")]);
            let unloadable = store.unloadable_monitors().await.unwrap();
            let [UnloadableMonitor { id, error }] = unloadable.as_slice() else {
                panic!("not one unloadable: {unloadable:?}")
            };
            assert_eq!(id.as_ref(), Some(&legacy.id));
            let shown = error.to_string();
            assert!(shown.contains("of the row where id = 'ui-1'"), "{shown}");
            assert!(shown.contains(r#"header name "Accept Language" is not valid"#), "{shown}");
            assert!(!shown.contains("text/html"), "the header's value is shown: {shown}");
        }

        async fn a_rule_breaking_row_does_not_hide_the_others(db) {
            let store = db.fresh().await;
            let fine = tcp("fine");
            store.insert_monitor(&fine).await.unwrap();
            let fast = tcp("fast");
            store.insert_monitor(&fast).await.unwrap();
            // Below the 1s minimum, as an older version or a hand edit could store.
            with_pool!(store, pool => {
                sqlx::query("UPDATE monitors SET interval = '500ms' WHERE id = $1")
                    .bind(fast.id.as_str())
                    .execute(pool)
                    .await
                    .unwrap();
            });

            assert_eq!(store.monitors().await.unwrap(), std::slice::from_ref(&fine));
            assert_matches!(store.monitor(&fast.id).await, Err(Error::Corrupt { .. }));
            // Its source still reads, so it can still be deleted.
            assert_eq!(store.monitor_from_file(&fast.id).await.unwrap(), Some(true));
            assert_eq!(store.monitor_from_file(&MonitorId::new("nope")).await.unwrap(), None);
            assert!(store.delete_monitor(&fast.id).await.unwrap());
            assert!(store.unloadable_monitors().await.unwrap().is_empty());
        }

        async fn names_are_unique(db) {
            let store = db.fresh().await;
            store.insert_monitor(&tcp("a")).await.unwrap();
            let err = store.insert_monitor(&http_ui("ui-1", "a")).await.unwrap_err();
            assert_matches!(err, Error::NameTaken(name) if name == "a");

            store.insert_monitor(&http_ui("ui-2", "b")).await.unwrap();
            let err = store.update_monitor(&http_ui("ui-2", "a")).await.unwrap_err();
            assert_matches!(err, Error::NameTaken(name) if name == "a");

            // A clash on the id is not one on the name.
            let err = store.insert_monitor(&http_ui("ui-2", "c")).await.unwrap_err();
            assert_matches!(err, Error::Db(e) if is_unique_violation(&e));
        }

        async fn file_monitors_upsert_idempotently_by_name(db) {
            let store = db.fresh().await;
            let api = tcp("api");
            store.upsert_file_monitor(&api).await.unwrap();
            store.upsert_file_monitor(&api).await.unwrap();
            assert_eq!(store.monitors().await.unwrap(), std::slice::from_ref(&api));

            let mut parts = api.into_parts();
            parts.retries = 7;
            parts.badges = true;
            parts.labels.insert("team".to_owned(), "core".to_owned());
            let api = Monitor::new(parts).unwrap();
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
