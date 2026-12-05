---
id: TASK-0232
title: 'store: one monitor row that breaks a monitor or check rule fails Store::monitors() for every monitor'
status: Done
assignee: []
created_date: '2026-12-05 10:37'
updated_date: '2026-12-05 13:41'
labels:
  - code-review-rust
  - error-handling
dependencies: []
modified_files:
  - crates/store/src/monitors.rs
priority: medium
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/monitors.rs:294` (monitors), `crates/store/src/monitors.rs:44` (decode)

**What**: `decode` now builds each row through `Monitor::new` and the validating `Check` deserializers, so a row that breaks a rule (interval below 1s, a reserved label, a wrong-scheme database/Redis/MQTT/WebSocket URL, a handshake header, a push token under 16 characters) decodes as `Error::Corrupt`. `monitors()` collects with `Result<Vec<_>>`, so that single row fails the whole list, which the scheduler, the list page, metrics and the API all read.

**Why it matters**: rows written by hand, restored from an old backup or saved by an older version used to load and now take every monitor down with them. The rules themselves are right; the blast radius of one bad row is not.

**Origin**: discovered during TASK-0224 while fixing TASK-0196 / TASK-0195.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A stored monitor row that breaks a monitor or check rule is skipped (and reported with its row key) or surfaced per monitor, without failing Store::monitors() for the other rows
- [x] #2 A test stores one rule-breaking row beside a valid one and shows the valid one still loads

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Fixed in a4ad25f on code-review/run-20261205: Store::monitors() logs a row that does not decode (Error::Corrupt, with its row key) and leaves it out; other errors still fail the list. Store::monitor() still reports the row. Tests: a_corrupt_monitor_is_left_out_of_the_list_and_named, a_rule_breaking_row_does_not_hide_the_others (a stored 500ms interval beside a valid monitor). Also raised twice by CodeRabbit (crates/core/src/monitor.rs, crates/core/src/check/database.rs).
<!-- SECTION:NOTES:END -->
