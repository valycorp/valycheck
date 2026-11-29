---
id: TASK-0016
title: 'core: rollup maths (uptime %, avg, p95)'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-28 22:31'
labels:
  - phase-1
  - core
dependencies:
  - TASK-0013
parent_task_id: 'TASK-0002'
modified_files:
  - crates/core/src/rollup.rs
priority: medium
ordinal: 1000
dedup_key: 'plan-p1-rollup'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Pure functions/types for bucket aggregates: up/down/maintenance counts, uptime %, avg and p95 response time, and merging buckets (minute→hour→day). p95 merge strategy must be documented (e.g. keep a small histogram per bucket, since p95s cannot be averaged).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Merge of buckets is associative (proptest)
- [x] #2 Uptime % excludes maintenance/paused time per documented rule

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Rollup { up, down, excluded, latency_total, latency: LatencyHistogram } with record(&Beat) and merge. Uptime counts check verdicts (pending failures are down); maintenance/paused beats are excluded from both sides. Latency stats cover up beats only. p95 from a fixed 66-bucket histogram (2^(1/4) steps, 1ms..65.5s + overflow), merged by adding counts; reports the bucket upper bound (overstates by at most 19% for latencies from 1ms to 65.536s; a latency above 65.536s reports as 65.536s and so understates). Counts are u32 and saturate. counts()/from_counts() for storage.
<!-- SECTION:NOTES:END -->
