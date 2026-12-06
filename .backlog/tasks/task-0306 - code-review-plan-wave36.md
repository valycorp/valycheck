---
id: TASK-0306
title: 'code-review-plan-wave36'
status: Done
assignee: []
created_date: '2026-12-05 20:30'
updated_date: '2026-12-06 09:00'
labels:
  - code-review-wave
dependencies:
  - TASK-0280
  - TASK-0281
  - TASK-0282
  - TASK-0283
  - TASK-0285
  - TASK-0286
modified_files:
  - crates/store/migrations-postgres/0007_maintenance.sql
  - crates/store/migrations/0007_maintenance.sql
  - crates/store/src/admin.rs
  - crates/store/src/alerts.rs
  - crates/store/src/backup.rs
  - crates/store/src/beats.rs
  - crates/store/src/codec.rs
  - crates/store/src/database.rs
  - crates/store/src/error.rs
  - crates/store/src/maintenance.rs
  - crates/store/src/monitors.rs
  - crates/store/src/rollup.rs
  - crates/store/src/tokens.rs
  - crates/store/src/totp.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Store: repositories, error contract, codec, schema and backup
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
Refusals the schema makes surface as a bare Error::Db, so callers cannot tell them apart (TASK-0280). A deleted maintenance window id is handed to the next one on SQLite but never on Postgres (TASK-0281). backup removes its .partial file by hand at three exits with no guard (TASK-0282). latest_alerts is never run with more fingerprints than one chunk (TASK-0283). The serde_json error mapping to Error::encode is written by hand at six sites (TASK-0285). PostgresUrl and TotpKey open with a long first doc paragraph (TASK-0286).
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: TASK-0305 (crates/store/src/rollup.rs)

Branch: code-review/TASK-0306
Worktree: /Users/rsvaleri/projects/.wave-TASK-0306

<!-- SECTION:NOTES:END -->
