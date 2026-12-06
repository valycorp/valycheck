---
id: TASK-0317
title: 'PERF-16: A lagged list subscriber''s snapshot re-reads a day of rollups for every monitor, per subscriber'
status: To Do
assignee: []
created_date: '2026-12-06 09:49'
updated_date: '2026-12-06 15:05'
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
- [ ] #1 Snapshots taken for subscribers lagging on the same burst share one read of the rows, or a measurement shows it is not worth it and the task records that.
<!-- AC:END -->
