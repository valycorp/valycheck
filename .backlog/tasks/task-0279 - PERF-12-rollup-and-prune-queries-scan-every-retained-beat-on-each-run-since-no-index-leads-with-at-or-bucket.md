---
id: TASK-0279
title: 'PERF-12: rollup and prune queries scan every retained beat on each run, since no index leads with at or bucket'
status: To Do
assignee: []
created_date: '2026-12-05 20:16'
updated_date: '2026-12-05 20:30'
labels:
  - code-review-rust
  - performance
dependencies: []
parent_task_id: 'TASK-0305'
modified_files:
  - crates/store/migrations/0001_init.sql
  - crates/store/migrations-postgres/0001_init.sql
  - crates/store/migrations/0002_rollups.sql
  - crates/store/migrations-postgres/0002_rollups.sql
  - crates/store/src/rollup.rs
priority: medium
ordinal: 1000
dedup_key: 'PERF-12:crates/store/migrations/0001_init.sql:beats_monitor_at'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/migrations/0001_init.sql:29` and `crates/store/migrations-postgres/0001_init.sql:33` (`CREATE INDEX beats_monitor_at ON beats (monitor_id, at)`, the only index on `beats`), `crates/store/migrations/0002_rollups.sql` (the rollup tables are keyed `(monitor_id, bucket)` only); the queries are `crates/store/src/rollup.rs:290` (`rollups_of_beats`), `:310` (`rollups_of_rollups`), `:414` and `:416` (`prune`)

**What**: the upkeep jobs filter by time alone, but every index they could use starts with `monitor_id`, so each statement walks the whole table:

- `rollups_of_beats`: `FROM beats WHERE at >= $1 AND at < $2`. `EXPLAIN QUERY PLAN` on this crate's own schema (SQLite 3.54, throwaway database built from `migrations/0001_init.sql`) reports `SCAN beats`.
- `prune`: `DELETE FROM beats WHERE id IN (SELECT id FROM beats WHERE at < $1 LIMIT $2)` reports `LIST SUBQUERY … SCAN beats USING COVERING INDEX beats_monitor_at`: a walk of the whole index, repeated once per batch of 10 000, and the last batch (often zero rows) always walks everything that is left.
- `rollups_of_rollups` and the `bucket < $1` / `MIN(bucket)` statements have the same shape over `rollup_minutely` and `rollup_hourly`, whose primary key is `(monitor_id, bucket)`.

Nothing runs `ANALYZE`, so SQLite has no statistics to choose a skip-scan from, and on Postgres a b-tree on `(monitor_id, at)` cannot serve a predicate on `at` alone either.

**Why it matters**: the binary runs `roll_up` then `prune` every minute (`src/jobs.rs`, `EVERY`), with a default retention of 30 days. Each run reads the chunk inside `BEGIN IMMEDIATE` (on SQLite) or under the advisory lock (on Postgres), so for as long as the scan lasts no `append_beat`, `set_state` or monitor edit can write; on SQLite they fail with `database is locked` after the 5 s `BUSY_TIMEOUT`. The scan grows with the retained beats (30 days at a 30 s interval is 86 400 beats a day per monitor), so the write lock is held longer every week, for a chunk that usually holds one minute of data. `PRUNE_BATCH` is documented as keeping the write lock brief "however large the backlog", which the full walks undo.

**Note on the rule**: no PERF rule names database query plans. PERF-12 (replace a linear scan with an indexed lookup when data has two-level keys) is the nearest, so this is filed under it.

<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 An index whose first column is the time (at on beats, bucket on rollup_minutely and rollup_hourly) exists on both backends, added by a migration present under the same name in migrations/ and migrations-postgres/
- [ ] #2 On SQLite, EXPLAIN QUERY PLAN for the rollup range read and for the prune subquery reports an index search, not SCAN beats or a walk of beats_monitor_at; a store test asserts it
- [ ] #3 The rollup and prune results are unchanged: synthetic_months_roll_up_and_prune, a_backlog_larger_than_a_batch_is_pruned_whole and racing_runs_of_either_job_add_up_to_one_run pass on both backends
- [ ] #4 The duration of roll_up and of prune (the store_query metric) is recorded before and after on a seeded 30-day set of beats and is no longer proportional to the retained rows
<!-- AC:END -->
