---
id: TASK-0228
title: 'code-review-plan-wave23'
status: Done
assignee: []
created_date: '2026-12-05 10:16'
updated_date: '2026-12-05 10:31'
labels:
  - code-review-wave
dependencies:
  - TASK-0205
  - TASK-0206
modified_files:
  - crates/store/src/error.rs
  - crates/store/src/monitors.rs
  - crates/store/src/beats.rs
  - crates/store/src/alerts.rs
  - crates/store/src/tokens.rs
  - crates/store/src/maintenance.rs
  - crates/store/src/rollup.rs
  - crates/store/src/database.rs
priority: medium
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
code-review-plan-wave23
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
store: row context in corrupt-row errors, PGSSLMODE read through a testable seam
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: none recorded. Likely implicit overlap with TASK-0224 (wave19) on crates/store/src/monitors.rs (decode path).

Branch: code-review/TASK-0228
Worktree: /Users/rsvaleri/projects/.wave-TASK-0228

<!-- SECTION:NOTES:END -->
