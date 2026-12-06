---
id: TASK-0317
title: 'PERF-16: A lagged list subscriber''s snapshot re-reads a day of rollups for every monitor, per subscriber'
status: Done
assignee: []
created_date: '2026-12-06 09:49'
updated_date: '2026-12-06 15:14'
labels:
  - code-review-rust
  - performance
dependencies: []
parent_task_id: 'TASK-0323'
modified_files:
  - crates/web/src/sse.rs
  - crates/web/src/list.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/sse.rs` (`Feed::snapshot`), `crates/web/src/list.rs` (`rows`)

**What**: TASK-0292 made a beat's live row render once for every list subscriber (`sse::LiveRows`). The lag snapshot still calls `list::rows` per lagged subscriber, which reads every monitor's day of minutely rollups. Several subscribers lagging on one burst each repeat the whole read.

**Why it matters**: low; lag is rare, but a burst that lags every open list at once multiplies the heaviest read the list does by the number of tabs, competing with the scheduler's writes for the pool.

**Origin**: discovered during TASK-0307 while fixing TASK-0292 (its description names the snapshot; its ACs cover only the beat path). Measure first (PERF-6).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Snapshots taken for subscribers lagging on the same burst share one read of the rows, or a measurement shows it is not worth it and the task records that.

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Measured first (PERF-6), in TASK-0323: release build, Apple M4 Pro, machine under load (load avg ~13 from concurrent wave builds), SQLite, each monitor holding a full day of minutely rollups (1440 beats rolled up). `list::rows` (the lag snapshot read): 50 monitors 139 ms per call, 4 concurrent 612 ms, 16 concurrent 2.35 s; 200 monitors 537 ms per call, 4 concurrent 2.45 s, 16 concurrent 9.6 s. Cost is linear in subscribers and serialises on the pool, so a burst lagging many tabs holds the pool for seconds against the scheduler's writes: worth fixing.

Fix: `LiveRows` gained a `snapshot` slot (a `Weak` to the read in flight, crates/web/src/sse.rs). List subscribers lagging together join the in-flight read; a finished read is never served again (dropped with its last waiter and skipped once initialised), and a failed read is retried by the next waiter. Trade-off, documented in the module doc: a joiner resubscribed after the shared read began, so a beat published in that gap (and read before it landed) shows from its monitor's next event, the same as any beat a lagged subscriber lost. Test: `subscribers_lagging_together_share_one_snapshot_read`. The measurement probe was a throwaway ignored test and is not committed.
<!-- SECTION:NOTES:END -->
