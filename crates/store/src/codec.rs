//! Conversions between domain values and their column representations.

use std::time::Duration;

use jiff::Timestamp;
use sqlx::{Decode, Postgres, Row as _, Sqlite, Type, postgres::PgRow, sqlite::SqliteRow};
use valycheck_core::{Health, Source};

use crate::{Error, Result};

/// A column value both drivers decode, such as `String`, `i64`, `bool` or
/// an `Option` of one.
pub trait Value:
    for<'r> Decode<'r, Sqlite> + Type<Sqlite> + for<'r> Decode<'r, Postgres> + Type<Postgres>
{
}

impl<T> Value for T where
    T: for<'r> Decode<'r, Sqlite> + Type<Sqlite> + for<'r> Decode<'r, Postgres> + Type<Postgres>
{
}

/// A result row of either backend, read by column name, so one decoder
/// serves both.
pub trait Columns {
    /// The value of `column`.
    fn col<T: Value>(&self, column: &str) -> Result<T>;
}

impl Columns for SqliteRow {
    fn col<T: Value>(&self, column: &str) -> Result<T> {
        Ok(self.try_get(column)?)
    }
}

impl Columns for PgRow {
    fn col<T: Value>(&self, column: &str) -> Result<T> {
        Ok(self.try_get(column)?)
    }
}

/// `decode(row)` for a `row` of `table`: a value in it that no longer
/// decodes is reported with the row's key, which `key` builds only then.
pub fn decode_row<R: Columns, T>(
    row: &R,
    table: &'static str,
    key: impl FnOnce(&R) -> Result<String>,
    decode: impl FnOnce(&R) -> Result<T>,
) -> Result<T> {
    decode(row).map_err(|e| e.in_row(table, || key(row)))
}

/// `column = '<its text>'`, quoted as SQL, to name a row by a text key.
pub fn text_key(row: &impl Columns, column: &str) -> Result<String> {
    let value: String = row.col(column)?;
    Ok(format!("{column} = '{}'", value.replace('\'', "''")))
}

/// `column = <its integer>`, to name a row by an integer key.
pub fn int_key(row: &impl Columns, column: &str) -> Result<String> {
    Ok(format!("{column} = {}", row.col::<i64>(column)?))
}

/// Whether `text` is blank as the schema's `CHECK (trim(text) <> '')` reads
/// it: SQL's `trim` strips spaces only, not every whitespace character.
pub fn blank(text: &str) -> bool {
    text.trim_matches(' ').is_empty()
}

/// A health as its `health` and `attempt` columns.
pub fn health_to_db(health: Health) -> (&'static str, i64) {
    match health {
        Health::Up => ("up", 0),
        Health::Down => ("down", 0),
        Health::Pending { attempt } => ("pending", i64::from(attempt)),
        Health::Maintenance => ("maintenance", 0),
        Health::Paused => ("paused", 0),
    }
}

/// A health from its `health` and `attempt` columns.
pub fn health_from_db(health: &str, attempt: i64) -> Result<Health> {
    match (health, attempt) {
        ("up", 0) => Ok(Health::Up),
        ("down", 0) => Ok(Health::Down),
        ("maintenance", 0) => Ok(Health::Maintenance),
        ("paused", 0) => Ok(Health::Paused),
        ("pending", n) if n > 0 => u8::try_from(n)
            .map(|attempt| Health::Pending { attempt })
            .map_err(|e| Error::corrupt("attempt", e)),
        _ => Err(Error::corrupt(
            "health",
            format!("unknown health `{health}` with attempt {attempt}"),
        )),
    }
}

/// A source as its column text.
pub const fn source_to_db(source: Source) -> &'static str {
    match source {
        Source::File => "file",
        Source::Ui => "ui",
    }
}

/// A source from its column text.
pub fn source_from_db(source: &str) -> Result<Source> {
    match source {
        "file" => Ok(Source::File),
        "ui" => Ok(Source::Ui),
        other => Err(Error::corrupt("source", format!("unknown source `{other}`"))),
    }
}

/// A timestamp as microseconds since the Unix epoch.
///
/// Sub-microsecond precision is dropped.
pub fn time_to_db(at: Timestamp) -> i64 {
    at.as_microsecond()
}

/// A timestamp from microseconds since the Unix epoch.
pub fn time_from_db(column: &'static str, micros: i64) -> Result<Timestamp> {
    Timestamp::from_microsecond(micros).map_err(|e| Error::corrupt(column, e))
}

/// A value as the JSON text of a column.
///
/// # Errors
///
/// [`Error::Encode`] for `what` when the value cannot be serialized.
pub fn json_to_db<T: serde::Serialize + ?Sized>(what: &'static str, value: &T) -> Result<String> {
    serde_json::to_string(value).map_err(|e| Error::encode(what, e))
}

/// A value from the JSON text of `column`.
///
/// # Errors
///
/// [`Error::Corrupt`] for `column` when the text is not such a value.
pub fn json_from_db<T: serde::de::DeserializeOwned>(column: &'static str, json: &str) -> Result<T> {
    serde_json::from_str(json).map_err(|e| Error::corrupt(column, e))
}

/// A duration as whole microseconds; sub-microsecond precision is dropped.
pub fn duration_to_db(duration: Duration) -> Result<i64> {
    i64::try_from(duration.as_micros())
        .map_err(|_| Error::encode("duration", format!("{duration:?} is too long to store")))
}

/// A duration from whole microseconds.
pub fn duration_from_db(column: &'static str, micros: i64) -> Result<Duration> {
    u64::try_from(micros).map(Duration::from_micros).map_err(|e| Error::corrupt(column, e))
}

#[cfg(test)]
mod tests {
    use std::assert_matches;

    use super::*;

    #[test]
    fn every_health_round_trips() {
        for health in [
            Health::Up,
            Health::Down,
            Health::Pending { attempt: 1 },
            Health::Pending { attempt: u8::MAX },
            Health::Maintenance,
            Health::Paused,
        ] {
            let (name, attempt) = health_to_db(health);
            assert_eq!(health_from_db(name, attempt).unwrap(), health);
        }
    }

    #[test]
    fn inconsistent_health_is_corrupt() {
        for (name, attempt) in [("pending", 0), ("pending", 256), ("up", 1), ("sideways", 0)] {
            assert_matches!(health_from_db(name, attempt), Err(Error::Corrupt { .. }));
        }
    }

    #[test]
    fn blank_strips_spaces_only_as_the_schema_does() {
        for blank_text in ["", "   "] {
            assert!(blank(blank_text), "{blank_text:?}");
        }
        for text in ["x", " x ", "\tx", " \t ", "\n "] {
            assert!(!blank(text), "{text:?}");
        }
    }

    #[test]
    fn durations_and_times_round_trip_at_microsecond_precision() {
        let d = Duration::from_micros(1_234_567);
        assert_eq!(duration_from_db("d", duration_to_db(d).unwrap()).unwrap(), d);
        assert_matches!(duration_to_db(Duration::MAX), Err(Error::Encode { what: "duration", .. }));
        assert_matches!(duration_from_db("d", -1), Err(Error::Corrupt { column: "d", .. }));
        let at = Timestamp::from_microsecond(1_764_000_000_123_456).unwrap();
        assert_eq!(time_from_db("at", time_to_db(at)).unwrap(), at);
    }
}
