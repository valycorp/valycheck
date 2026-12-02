---
id: TASK-0128
title: 'ERR-1: manage: store and scheduler-control failures become a 500 page with nothing logged'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:32'
labels:
  - code-review-rust
  - idioms
dependencies: []
parent_task_id: 'TASK-0162'
modified_files:
  - crates/web/src/manage.rs
priority: medium
ordinal: 1000
dedup_key: 'ERR-1:crates/web/src/manage.rs:internal'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/manage.rs:80-84` (`fn internal<E>(_cause: E) -> Failure`); call sites `crates/web/src/manage.rs:101, 129, 133, 142, 202, 266, 287, 337`

**What**: Same shape as the auth helper: `internal` drops the cause and nothing logs it, so a failed `insert_monitor`, `update_monitor`, `set_state`, `delete_monitor` or `getrandom::fill` is answered with a generic 500 and no log line. In particular `store.insert_monitor` can return `Error::NameTaken` when two creates race past `check_name_free` (`manage.rs:138-145`); that too becomes an unexplained 500.

**Why it matters**: Monitor changes are the main write path of the UI; a failure there cannot be diagnosed after the fact.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `manage::internal` logs the cause with `tracing::error!` before returning `Failure::Internal`
- [x] #2 A name collision reported by the store on insert/update is shown as the same form error `check_name_free` produces, not as a 500

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.06; parent link cleared at triage so the finding can join a wave.

manage::internal logs the cause with tracing::error!(error = %cause). A store failure on insert/update goes through store_failed, which re-runs check_name_free: a name another monitor took since the check (the race, surfaced by the UNIQUE index as a Db error) becomes the same form error; anything else is a logged 500.

<!-- SECTION:NOTES:END -->
