---
id: TASK-0369
title: 'store: the Postgres migrations Store::connect runs have no client-side deadline, so a connection that goes silent during startup hangs the start'
status: Done
assignee: []
created_date: '2026-12-12 23:36'
updated_date: '2026-12-13 00:08'
labels:
  - code-review-rust
  - async
dependencies: []
parent_task_id: 'TASK-0375'
modified_files:
  - crates/store/src/lib.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/lib.rs` (`Store::connect_postgres`, the `sqlx::migrate!("./migrations-postgres").run(&pool)` line)

**What**: TASK-0358 bounded every Postgres store call and rollup statement on the client with `ANSWER_WITHIN`, but the migrations `Store::connect` runs at startup are left unbounded: sqlx's migrator takes an advisory lock and runs each migration with no client-side deadline. A connection that goes silent during startup migrations hangs the start for as long as the kernel keeps the socket. Bounding the whole run with `ANSWER_WITHIN` would be wrong (a migration may legitimately run long on a large table), so this needs a per-migration bound or a startup deadline of its own.

**Why it matters**: a valycheck start against a remote Postgres whose route goes dark mid-migration hangs with nothing logged instead of failing and being restarted by its supervisor.

**Origin**: discovered during TASK-0363 while fixing TASK-0358.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A start whose Postgres connection goes silent during migrations fails within a stated bound instead of hanging, without bounding a legitimately long migration by ANSWER_WITHIN

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Postgres migrations now run under MIGRATE_WITHIN (30 minutes, all migrations together; crates/store/src/lib.rs migrate_postgres), failing the start with Error::NoAnswer instead of hanging. Separate from ANSWER_WITHIN so a long migration is not cut at 3 minutes. Postgres test migrations_on_a_silent_connection_fail_within_their_bound (run by the_store_suite_passes_on_postgres) silences the connection and checks the bound.
<!-- SECTION:NOTES:END -->
