---
id: TASK-0056
title: 'Optional Postgres store'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-30 21:25'
labels:
  - phase-7
  - store
dependencies:
  - TASK-0021
parent_task_id: 'TASK-0008'
modified_files: []
priority: low
ordinal: 1000
dedup_key: 'plan-p7-pg'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Only when demanded. Keep SQLite default; introduce the abstraction then, not earlier (plan principle 4).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Store test suite runs against both backends

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Postgres store behind VALYCHECK_DATABASE_URL (SQLite stays the default). Store holds an enum over the SqlitePool and PgPool; SQL is shared ($N parameters, ON CONFLICT upserts, RETURNING), migrations-postgres/ mirrors migrations/ (a test checks they match), rollup/prune lock with an advisory lock on Postgres, sessions use tower-sessions' PostgresStore through a Sessions enum. valycheck backup and VALYCHECK_BACKUP_INTERVAL refuse Postgres; README documents pg_dump. Store suite: 27 cases written once via store_tests!, run on SQLite in ops test and on a postgres:17-alpine container in the #[ignore]d the_store_suite_passes_on_postgres (ops qa).
<!-- SECTION:NOTES:END -->
