---
id: TASK-0021
title: 'store: rollup and retention jobs'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 11:03'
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
- [x] #1 Synthetic months of beats roll up and prune correctly
- [x] #2 Re-running a job is a no-op
- [x] #3 Query API for chart ranges (24h/7d/30d/1y) reads only rollup tables

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
From TASK-0016 (PR #8) and TASK-0020 (PR #10): core LatencyHistogram (66 log buckets plus overflow) exposes counts()/from_counts() for persistence. The store rollup tables carry a `latency` JSON column; check it fits the histogram and add a migration if not.

Done in PR (feat/store-rollups). crates/store/src/rollup.rs: Store::roll_up(now) -> RollupReport, Store::prune(now, retention: Duration) -> PruneReport, Store::rollups(id, ChartRange, now) -> Vec<Bucket { start, rollup: core Rollup }>. Migration 0002 reshapes the rollup tables to core Rollup (up/down/excluded/latency_total_us/latency JSON counts array; the 0001 per-health columns did not fit), adds rollup_watermarks and time indexes. Deviations: a fixed 5-minute settle delay before a minute is rolled up (later-stored beats are not rolled up); prune also drops minutely buckets older than 2 days and hourly older than 32 days, never anything not yet rolled into the next level. Chart ranges: Day=minutely, Week/Month=hourly, Year=daily; empty buckets are absent (charts fill gaps). Recorded in PLAN.md Decisions.

<!-- SECTION:NOTES:END -->
