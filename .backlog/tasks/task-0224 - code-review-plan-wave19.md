---
id: TASK-0224
title: 'code-review-plan-wave19'
status: Done
assignee: []
created_date: '2026-12-05 10:16'
updated_date: '2026-12-05 10:37'
labels:
  - code-review-wave
dependencies:
  - TASK-0195
  - TASK-0196
  - TASK-0197
modified_files:
  - crates/core/src/check.rs
  - crates/core/src/check/push.rs
  - crates/core/src/check/websocket.rs
  - crates/core/src/check/database.rs
  - crates/core/src/check/mqtt.rs
  - crates/core/src/monitor.rs
  - crates/core/src/step.rs
priority: medium
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
code-review-plan-wave19
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
core domain invariants: Check/Monitor rules enforced by construction, plus the step() property test
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: none recorded. Likely implicit overlap with TASK-0228 (wave23): enforcing Check/Monitor rules at decode may touch crates/store/src/monitors.rs, which is in wave23 scope.

Branch: code-review/TASK-0224
Worktree: /Users/rsvaleri/projects/.wave-TASK-0224

<!-- SECTION:NOTES:END -->
