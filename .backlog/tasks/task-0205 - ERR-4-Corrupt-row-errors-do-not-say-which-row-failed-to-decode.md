---
id: TASK-0205
title: 'ERR-4: Corrupt-row errors do not say which row failed to decode'
status: Done
assignee: []
created_date: '2026-12-04 23:48'
updated_date: '2026-12-05 10:29'
labels:
  - code-review-rust
  - err
dependencies: []
parent_task_id: 'TASK-0228'
modified_files:
  - crates/store/src/error.rs
  - crates/store/src/monitors.rs
  - crates/store/src/beats.rs
  - crates/store/src/alerts.rs
  - crates/store/src/tokens.rs
  - crates/store/src/maintenance.rs
  - crates/store/src/rollup.rs
priority: medium
ordinal: 1000
dedup_key: 'ERR-4:crates/store/src/error.rs:Error::Corrupt'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/error.rs:14 (variant), crates/store/src/error.rs:48 (constructor), crates/store/src/error.rs:62 (message); raised without row identity at crates/store/src/monitors.rs:51, crates/store/src/monitors.rs:52, crates/store/src/monitors.rs:53, crates/store/src/monitors.rs:56, crates/store/src/beats.rs:39, crates/store/src/beats.rs:45, crates/store/src/alerts.rs:85, crates/store/src/alerts.rs:86, crates/store/src/alerts.rs:97, crates/store/src/tokens.rs:122, crates/store/src/tokens.rs:140, crates/store/src/maintenance.rs:26, crates/store/src/rollup.rs:194, crates/store/src/rollup.rs:197`

**What**: `Error::Corrupt { column, reason }` carries only a bare column name and the decoder's reason. Every row decoder (`monitors::decode`, `beats::decode`, `alerts::decode_alert`/`decode_send`, `tokens::decode`, `maintenance::decode`, `rollup::decode_rollup`) builds it through `Error::corrupt(column, e)` with no table and no key of the row being decoded, so the message is e.g. "corrupt value in `check_json`: unknown variant ...". Column names also repeat across tables (`labels` in monitors and alerts, `at` in beats and notifications, `scopes`/`latency` only once), so even the table is ambiguous. The list queries (`Store::monitors`, `open_alerts`, `windows`, `tokens`, `rollups`) collect into `Result<Vec<_>>`, so one bad row fails the whole call with that context-free error.

**Why it matters**: The crate documents that a stored check which no longer parses is left in place and "loading it reports it corrupt" (monitors.rs `rewrite_legacy_pointers`), so this is an expected operational failure, not an impossible one. When it happens, `Store::monitors()` fails as a whole: the binary's `sync_at_startup` propagates it with `?` and the web list, status, metrics and API handlers return an error, yet the logged message names neither the monitor id nor the table. The operator has to bisect the database by hand to find the row to fix or delete.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `Error::Corrupt` identifies the table and the row key (monitor id, alert fingerprint and start, token id, window id, or monitor id and bucket) of the value that failed to decode, and its `Display` shows them
- [x] #2 Each decoder attaches that identity once, at the decode function, not at every `map_err` call site
- [x] #3 A test stores an undecodable `check_json` for one monitor and asserts the error from `Store::monitors()` names that monitor's id

<!-- AC:END -->
