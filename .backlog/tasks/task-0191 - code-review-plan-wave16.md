---
id: TASK-0191
title: 'code-review-plan-wave16'
status: Done
assignee: []
created_date: '2026-12-02 22:24'
updated_date: '2026-12-02 22:30'
labels:
  - code-review-wave
dependencies:
  - TASK-0188
  - TASK-0189
modified_files:
  - crates/store/src/rollup.rs
  - crates/store/src/alerts.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
code-review-plan-wave16
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
Store query hygiene: bound prune deletes so the SQLite write lock is held briefly, and batch latest_alerts into one query.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: none

Branch: code-review/TASK-0191
Worktree: /Users/rsvaleri/projects/.wave-TASK-0191

<!-- SECTION:NOTES:END -->
