---
id: TASK-0020
title: 'store: SQLite schema, migrations and repositories'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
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
- [ ] #1 Migrations run on a fresh temp DB
- [ ] #2 Repository tests for CRUD, append, latest-N, state persistence
- [ ] #3 File-sourced monitors upsert idempotently by name
<!-- AC:END -->
