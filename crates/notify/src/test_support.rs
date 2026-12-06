//! Helpers shared by the test modules that build times, labels and
//! receivers.

use jiff::Timestamp;
use serde::Deserialize;
use valycheck_core::Labels;

use crate::{NamedReceiver, Receiver};

/// The time `secs` after the tests' origin, 2027-01-15T08:00:00Z.
pub(crate) fn at(secs: i64) -> Timestamp {
    Timestamp::from_second(secs.checked_add(1_800_000_000).unwrap()).unwrap()
}

/// The labels of `pairs`.
pub(crate) fn labels(pairs: &[(&str, &str)]) -> Labels {
    pairs.iter().map(|&(k, v)| (k.to_owned(), v.to_owned())).collect()
}

/// Every `[[receiver]]` of a TOML document.
pub(crate) fn receivers(toml: &str) -> Result<Vec<NamedReceiver>, String> {
    #[derive(Debug, Deserialize)]
    struct File {
        receiver: Vec<NamedReceiver>,
    }
    toml::from_str::<File>(toml).map(|f| f.receiver).map_err(|e| e.to_string())
}

/// The first `[[receiver]]` of a TOML document.
pub(crate) fn parse(toml: &str) -> Result<Receiver, String> {
    receivers(toml).map(|mut receivers| receivers.remove(0).receiver)
}
