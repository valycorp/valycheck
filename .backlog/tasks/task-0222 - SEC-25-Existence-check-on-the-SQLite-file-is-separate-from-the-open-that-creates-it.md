---
id: TASK-0222
title: 'SEC-25: Existence check on the SQLite file is separate from the open that creates it'
status: Done
assignee: []
created_date: '2026-12-04 23:48'
updated_date: '2026-12-05 10:30'
labels:
  - code-review-rust
  - sec
dependencies: []
parent_task_id: 'TASK-0229'
modified_files:
  - src/main.rs
  - src/backup.rs
priority: low
ordinal: 1000
dedup_key: 'SEC-25:src/main.rs:disable_totp'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/main.rs:132-137, src/backup.rs:99-105`

**What**: `disable_totp` (main.rs:132-137) tests `path.exists()` and then calls `Store::connect`, and `backup::once` (backup.rs:99-105) tests `db.try_exists()` and then calls `Store::open`. Both checks exist only because `Store::open` sets `create_if_missing(true)` (crates/store/src/lib.rs:160): the check and the open resolve the path independently. In `disable_totp` the check is `Path::exists()`, which also turns any I/O error (for example permission denied on the data directory) into `false`, so the command reports `no database at <path>` for a database that is there; `backup::once` uses `try_exists` and names the error, so the two copies of the same guard already disagree.

**Why it matters**: If the file disappears or is replaced between the check and the open, the command creates and migrates a fresh empty database and then reports success against it (TOTP `already off`, or a backup of an empty store) instead of failing. The window is small and needs access to the data directory, hence low, but the misleading `no database` message from `exists()` is reachable without any race.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Both commands open the SQLite store through a path that fails when the file is missing (a store open that does not set `create_if_missing`), instead of a separate `exists()` / `try_exists()` check before a creating open
- [x] #2 `valycheck admin disable-totp` no longer reports `no database` when the path cannot be inspected: the underlying I/O error is named
- [x] #3 The existing tests that a missing database fails and creates nothing still pass for both commands

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Added Store::open_existing (create_if_missing(false)) and app::open_existing_sqlite, used by disable_totp and backup::once; the existence check now only explains a failed open (try_exists, naming the I/O error). Test: an_existing_database_open_creates_nothing_and_names_why_it_failed; the e2e and backup missing-db tests still pass.
<!-- SECTION:NOTES:END -->
