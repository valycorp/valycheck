---
id: TASK-0188
title: 'CONC-2: Store::prune holds the database write lock across an unbounded delete'
status: Done
assignee: []
created_date: '2026-12-02 21:45'
updated_date: '2026-12-02 22:30'
labels:
  - code-review-rust
  - concurrency
dependencies: []
parent_task_id: 'TASK-0191'
modified_files:
  - crates/store/src/rollup.rs
priority: medium
ordinal: 1000
dedup_key: 'CONC-2:crates/store/src/rollup.rs:prune'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/rollup.rs:381-410` (`rollup_steps!` → `prune`), `crates/store/src/rollup.rs:418-420` (`sqlite::begin_exclusive` = `BEGIN IMMEDIATE`), `crates/store/src/lib.rs:103` (`BUSY_TIMEOUT` = 5 s)

**What**: `prune` opens one exclusive transaction and runs three `DELETE ... WHERE at/bucket < $1` statements with no row limit. On SQLite, `BEGIN IMMEDIATE` takes the database write lock for the whole transaction. The rollup job next to it purposely works in chunks of `CHUNK_BUCKETS` per transaction so that it never holds the lock for long. `prune` has no such bound. After a large backlog (the first prune once retention is shortened, a long stretch without prune running, or many monitors at a short interval), one prune can delete millions of beat rows in a single transaction.

**Why it matters**: While prune holds the lock, every `append_beat`, `save_alert`, `touch_token` and session write waits. Any write that waits longer than `BUSY_TIMEOUT` (5 s) fails with `SQLITE_BUSY`, so beats are lost and requests fail. On Postgres, one huge delete in one transaction causes WAL and lock bloat. This is CONC-2 ("hold locks briefly") applied to the database lock.

**Fix sketch**: Delete in bounded batches, one transaction per batch, as `roll_level` already does (for example `DELETE FROM beats WHERE id IN (SELECT id FROM beats WHERE at < $1 LIMIT N)`), and add up `PruneReport` across the batches.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 prune deletes in bounded batches, each in its own short transaction, so no single transaction's row count grows with the backlog
- [x] #2 PruneReport still reports the totals and the existing rollup/prune tests pass
- [x] #3 A test prunes a backlog larger than one batch and checks that every eligible row is gone

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
prune now reads its cutoffs once, then deletes each table in batches of PRUNE_BATCH (10,000) rows, one BEGIN IMMEDIATE / advisory-lock transaction per batch, summing PruneReport across batches. New test a_backlog_larger_than_a_batch_is_pruned_whole (batch 100, both backends). ops verify, ops test, ops qa (incl. Postgres) pass.
<!-- SECTION:NOTES:END -->
