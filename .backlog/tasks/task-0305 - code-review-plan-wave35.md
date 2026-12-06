---
id: TASK-0305
title: 'code-review-plan-wave35'
status: Done
assignee: []
created_date: '2026-12-05 20:30'
updated_date: '2026-12-06 01:20'
labels:
  - code-review-wave
dependencies:
  - TASK-0279
  - TASK-0284
  - TASK-0287
modified_files:
  - crates/store/migrations-postgres/0001_init.sql
  - crates/store/migrations-postgres/0002_rollups.sql
  - crates/store/migrations/0001_init.sql
  - crates/store/migrations/0002_rollups.sql
  - crates/store/src/rollup.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Store: rollup and prune
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
Rollup and prune queries scan every retained beat on each run, since no index leads with at or bucket (TASK-0279). prune zips three sequences into one for-loop header (TASK-0284). rollup.rs holds 587 lines of production code across four separable parts (TASK-0287). All three change rollup.rs, so they land together.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: TASK-0306 (crates/store/src/rollup.rs)

Branch: code-review/TASK-0305
Worktree: /Users/rsvaleri/projects/.wave-TASK-0305

<!-- SECTION:NOTES:END -->
