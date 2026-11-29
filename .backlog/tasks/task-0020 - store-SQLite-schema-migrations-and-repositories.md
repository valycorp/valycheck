---
id: TASK-0020
title: 'store: SQLite schema, migrations and repositories'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-28 22:32'
labels:
  - phase-1
  - store
dependencies:
  - TASK-0013
parent_task_id: 'TASK-0002'
modified_files:
  - crates/store/migrations
  - crates/store/src/lib.rs
priority: high
ordinal: 1000
dedup_key: 'plan-p1-store'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
sqlx SQLite (WAL, foreign keys on), embedded migrations. Tables: monitors (check stored as JSON of the core enum, source, labels), beats (monitor_id, at, health, latency, message), monitor_state (current Health for restart), rollup tables (minutely/hourly/daily). Repositories: monitor CRUD, upsert of File monitors by name, append beat, latest beats, current state. Use runtime-checked or offline `sqlx::query!` consistently (decide; offline mode needs `.sqlx` committed).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Migrations run on a fresh temp DB
- [x] #2 Repository tests for CRUD, append, latest-N, state persistence
- [x] #3 File-sourced monitors upsert idempotently by name

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Decisions:
- Runtime-checked sqlx::query everywhere (no query! macros): no DATABASE_URL or .sqlx offline data in CI; repository tests run every query on a migrated temp DB. sqlx features: runtime-tokio, sqlite-bundled, migrate, macros (macros only for migrate!, which embeds crates/store/migrations). Recorded in plans/PLAN.md Decisions.
- Health is stored as health TEXT + attempt INTEGER (attempt > 0 iff pending, CHECK-enforced); times/durations as integer microseconds; tables are STRICT.
- append_beat writes the beat and upserts monitor_state in one transaction; set_state covers health changes without a beat (pause).
- upsert_file_monitor uses INSERT ... ON CONFLICT(id) DO UPDATE (never REPLACE, which would cascade-delete beats); it refuses a non-file monitor (NotFromFile) and a name owned by a UI monitor (NameTaken).
- Rollup tables (rollup_minutely/hourly/daily) have counts per health plus a latency JSON column for core's latency aggregate (p95 needs a histogram, not merged p95s). TASK-0021 may add a migration if core's rollup type needs other columns.
<!-- SECTION:NOTES:END -->
