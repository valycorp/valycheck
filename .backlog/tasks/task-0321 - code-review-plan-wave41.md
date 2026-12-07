---
id: TASK-0321
title: 'code-review-plan-wave41'
status: Done
assignee: []
created_date: '2026-12-06 15:05'
updated_date: '2026-12-06 15:10'
labels:
  - code-review-wave
dependencies:
  - TASK-0311
  - TASK-0313
modified_files:
  - src/backup.rs
  - src/main.rs
  - src/app.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
code-review-plan-wave41
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
Backup/store-opening hygiene in src/backup.rs: move open_existing_sqlite to a neutral owner (0311) and correct the stale .partial doc on the scheduled job (0313).
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: TASK-0319 (src/app.rs), TASK-0323 (src/app.rs)

Branch: code-review/TASK-0321
Worktree: /Users/rsvaleri/projects/.wave-TASK-0321

<!-- SECTION:NOTES:END -->
