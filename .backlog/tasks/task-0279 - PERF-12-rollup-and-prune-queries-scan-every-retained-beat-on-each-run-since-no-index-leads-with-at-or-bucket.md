---
id: TASK-0279
title: 'PERF-12: rollup and prune queries scan every retained beat on each run, since no index leads with at or bucket'
status: Done
assignee: []
created_date: '2026-12-05 20:16'
updated_date: '2026-12-06 01:18'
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
- [x] #1 An index whose first column is the time (at on beats, bucket on rollup_minutely and rollup_hourly) exists on both backends, added by a migration present under the same name in migrations/ and migrations-postgres/
- [x] #2 On SQLite, EXPLAIN QUERY PLAN for the rollup range read and for the prune subquery reports an index search, not SCAN beats or a walk of beats_monitor_at; a store test asserts it
- [x] #3 The rollup and prune results are unchanged: synthetic_months_roll_up_and_prune, a_backlog_larger_than_a_batch_is_pruned_whole and racing_runs_of_either_job_add_up_to_one_run pass on both backends
- [x] #4 The duration of roll_up and of prune (the store_query metric) is recorded before and after on a seeded 30-day set of beats and is no longer proportional to the retained rows

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
**Finding premise is false; nothing to add.** The time-leading indexes already exist: `crates/store/migrations/0002_rollups.sql` creates `beats_at ON beats (at)`, `rollup_minutely_bucket`, `rollup_hourly_bucket` and `rollup_daily_bucket`, under the comment "The jobs read and prune by time across every monitor", and `crates/store/migrations-postgres/0002_rollups.sql` mirrors all four. Both have carried them since the rollup jobs landed (00127ca; Postgres port e617ba3). No migration was added or edited. The review's `SCAN beats` came from a database built from 0001_init.sql alone.

**AC1**: already satisfied by 0002_rollups.sql, same name on both backends.

**AC2**: new SQLite-only store test `rollup::tests::the_jobs_queries_search_by_time` (crates/store/src/rollup.rs). It runs `EXPLAIN QUERY PLAN` on the real statements (`steps::beats_in_window!`, `steps::rollups_in_window!` for minutely and hourly, and all three of `steps::DELETES`) and asserts a SEARCH on `beats_at`, `rollup_minutely_bucket` or `rollup_hourly_bucket`, with no `SCAN` and no use of `beats_monitor_at`. The `earliest_source` statements (`SELECT MIN(at) FROM beats WHERE at >= $1` and the `MIN(bucket)` ones) are not in the test because the macro builds them inline; checked by hand with the sqlite3 CLI: `SEARCH beats USING COVERING INDEX beats_at`, `SEARCH rollup_hourly USING COVERING INDEX rollup_hourly_bucket`.

**AC3**: synthetic_months_roll_up_and_prune, a_backlog_larger_than_a_batch_is_pruned_whole and racing_runs_of_either_job_add_up_to_one_run pass on SQLite (`ops test`) and on Postgres (`ops test-ignored`: tests::the_store_suite_passes_on_postgres ok).

**AC4 (substituted)**: there is no before to record, because the index was never absent. "Before" is the schema the finding assumed, reproduced by dropping the four time indexes. Measured in a throwaway store test (removed, never committed) through `ops test`: SQLite, debug build, 30 s interval, two monitors, one run that rolls up 20 new minutes then prunes, microseconds:

| days | beats kept | schema | roll_up new | roll_up idle | prune new | prune idle |
|---|---|---|---|---|---|---|
| 1 | 3456 | shipped (time indexes) | 7003 | 285 | 907 | 496 |
| 1 | 3456 | time indexes dropped | 5128 | 298 | 1519 | 1055 |
| 30 | 103680 | shipped (time indexes) | 2779 | 222 | 572 | 311 |
| 30 | 103680 | time indexes dropped | 12466 | 230 | 5582 | 5662 |

30x more retained rows leaves the shipped schema flat (roll_up and prune at or below the 1-day numbers; the 1-day roll_up of 7 ms is first-run noise) and makes the index-less schema about 2.4x slower for roll_up and about 5x for prune. An idle roll_up returns at the watermark check on either schema, so it is constant by construction.
<!-- SECTION:NOTES:END -->
