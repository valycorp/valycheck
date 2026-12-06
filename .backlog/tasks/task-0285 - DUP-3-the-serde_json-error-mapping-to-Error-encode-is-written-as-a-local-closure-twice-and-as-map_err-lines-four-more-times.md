---
id: TASK-0285
title: 'DUP-3: the serde_json error mapping to Error::encode is written as a local closure twice and as map_err lines four more times'
status: Done
assignee: []
created_date: '2026-12-05 20:17'
updated_date: '2026-12-06 08:52'
labels:
  - code-review-rust
  - duplication
dependencies: []
parent_task_id: 'TASK-0306'
modified_files:
  - crates/store/src/codec.rs
  - crates/store/src/monitors.rs
  - crates/store/src/alerts.rs
  - crates/store/src/tokens.rs
  - crates/store/src/rollup.rs
  - crates/store/src/maintenance.rs
priority: low
ordinal: 1000
dedup_key: 'DUP-3:crates/store/src/monitors.rs:Encoded::new'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/monitors.rs:33` and `crates/store/src/alerts.rs:138` (the same three-line closure `json`, copied); `crates/store/src/tokens.rs:117` (`scopes_to_db`), `crates/store/src/rollup.rs:333` (`write_bucket`); the decode side repeats `.map_err(|e| Error::corrupt("labels", e))` at `crates/store/src/monitors.rs:63` and `crates/store/src/alerts.rs:91`

**What**: every column stored as JSON maps `serde_json::Error` to `Error::encode(what, e)` by hand: once as a closure local to `Encoded::new`, again as the identical closure local to `save_alert`, and as single `.map_err` lines in `scopes_to_db`, `write_bucket`, `maintenance.rs:50` and the two `fingerprints_to_db` calls. The constructor, `Error::encode`, already exists in `error.rs`; what is repeated is the wiring, and the two closures are a literal copy.

**Why it matters**: `codec.rs` is where the other column conversions live (`time_to_db`, `health_to_db`, `duration_to_db`), so a `json_to_db(what, &value)` there is where a reader would look. Six sites that each remember the same mapping drift the day one wants more context (the monitor id, for instance), and the copied closure in `alerts.rs` would be the one left behind.

**Judgment**: the one-line `Error::corrupt(column, e)` mappings on the decode side are short, name a different column each and read clearly in place; they are listed for completeness and need not change.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 One helper in codec.rs serializes a value to JSON text as a column and maps serde_json::Error to Error::encode
- [x] #2 Neither monitors.rs nor alerts.rs defines a local json closure, and no other module maps serde_json::Error to Error::encode by hand
- [x] #3 Existing tests pass unchanged

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
`json_to_db(what, &value)` in `codec.rs`; the two local closures and the `map_err` lines in `alerts.rs`, `tokens.rs`, `maintenance.rs` and the rollup step are gone. The rollup site now lives in `crates/store/src/rollup/steps.rs` (`write_bucket`), since wave 35 moved it there. The helper takes the value, which needs `serde::Serialize` as its bound, so `serde.workspace = true` was added to `crates/store/Cargo.toml` (and one dependency line to `Cargo.lock`): the store was the only crate using `serde_json` without depending on `serde`.
<!-- SECTION:NOTES:END -->
