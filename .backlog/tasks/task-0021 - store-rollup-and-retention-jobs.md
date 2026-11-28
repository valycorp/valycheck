---
id: TASK-0021
title: 'store: rollup and retention jobs'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
labels:
  - phase-1
  - store
dependencies:
  - TASK-0020
  - TASK-0016
parent_task_id: 'TASK-0002'
modified_files:
  - crates/store/src/rollup.rs
priority: medium
ordinal: 1000
dedup_key: 'plan-p1-rollups'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Pulled forward from phase 6 because the phase-2 charts must never scan raw beats. Roll raw beats into minutely → hourly → daily buckets using core rollup maths; prune raw beats older than `VALYCHECK_RETENTION` (default 30d). Idempotent, resumable jobs run by the binary on an interval. Includes the phase-6 "retention test over synthetic months of beats".
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Synthetic months of beats roll up and prune correctly
- [ ] #2 Re-running a job is a no-op
- [ ] #3 Query API for chart ranges (24h/7d/30d/1y) reads only rollup tables
<!-- AC:END -->
