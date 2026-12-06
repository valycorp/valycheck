---
id: TASK-0323
title: 'code-review-plan-wave43'
status: Done
assignee: []
created_date: '2026-12-06 15:05'
updated_date: '2026-12-06 15:15'
labels:
  - code-review-wave
dependencies:
  - TASK-0317
  - TASK-0318
modified_files:
  - crates/web/src/sse.rs
  - crates/web/src/list.rs
  - crates/web/src/metrics.rs
  - crates/web/src/lib.rs
  - src/app.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
code-review-plan-wave43
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
web crate follow-ups: zeroize the metrics token copy held in web state (0318) and share the lag snapshot rollup read across lagged list subscribers, measure first (0317).
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: TASK-0319 (src/app.rs), TASK-0321 (src/app.rs)

Branch: code-review/TASK-0323
Worktree: /Users/rsvaleri/projects/.wave-TASK-0323

<!-- SECTION:NOTES:END -->
