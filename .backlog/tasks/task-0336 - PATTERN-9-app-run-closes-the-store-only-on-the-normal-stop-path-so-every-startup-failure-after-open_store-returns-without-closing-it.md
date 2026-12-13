---
id: TASK-0336
title: 'PATTERN-9: app::run closes the store only on the normal stop path, so every startup failure after open_store returns without closing it'
status: Done
assignee: []
created_date: '2026-12-12 17:27'
updated_date: '2026-12-12 23:38'
labels:
  - code-review-rust
  - idioms
dependencies: []
parent_task_id: 'TASK-0365'
modified_files:
  - src/app.rs
priority: low
ordinal: 1000
dedup_key: 'PATTERN-9:src/app.rs:run'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/app.rs:53` (`run`)

**What**: `run` opens the store at `src/app.rs:54` and calls `store.close().await` once, at `src/app.rs:106`, after the tasks have stopped. Five `?` exits in between return without it: a failed `sync_at_startup` (`src/app.rs:56-58`), a signal handler that cannot be registered (`src/app.rs:61-64`), a listen address that is taken (`src/app.rs:66-67`), `local_addr` (`src/app.rs:68-70`) and `Parts::build` (`src/app.rs:75-76`, an SMTP password variable that is unset, by which time the dispatcher task already holds a clone of the store).

Every other user of the store closes it on both outcomes: `set_password` and `disable_totp` in `src/main.rs:129-144` and `backup::once` in `src/backup.rs:53-56` bind the result, close, then return. `Store::close` is documented as "Closes every connection, checkpointing a SQLite WAL" (`crates/store/src/lib.rs:204`).

**Why it matters**: A taken listen address is one of the most common startup failures, and on that path the process exits with the pool dropped rather than closed, so the WAL is not checkpointed and a `-wal`/`-shm` pair is left next to the database (a startup may have just migrated it or synced file monitors into it). The data is still durable, hence low, but the cleanup is a call repeated at one exit instead of something every exit goes through, which PATTERN-9 warns about.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Every return from app::run after open_store succeeded closes the store, by one construct rather than a close call per exit (for example an inner fallible function whose result is bound before the close)
- [x] #2 A test or the e2e 'taken listen address' case shows the store closed (no WAL left to checkpoint) after a failed start

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.01; parent link cleared at triage so the wave can own it.

app::run now opens the store, binds the result of a new inner serve(settings, file, &store) and closes the store before returning it, so every exit after open_store closes it. tests/cli.rs a_taken_listen_address_is_named_in_the_startup_error_on_stderr now also asserts no valycheck.db-wal is left.

<!-- SECTION:NOTES:END -->
