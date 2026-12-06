---
id: TASK-0319
title: 'code-review-plan-wave39'
status: Done
assignee: []
created_date: '2026-12-06 15:05'
updated_date: '2026-12-06 15:18'
labels:
  - code-review-wave
dependencies:
  - TASK-0315
  - TASK-0316
modified_files:
  - src/app.rs
  - src/app/alerting.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
code-review-plan-wave39
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
SIGHUP reload completeness: the two root-crate halves of TASK-0288. Removed receivers must stop receiving (0315) and reloaded status pages/receivers must reach the web state (0316). Land together: 0316 publishes receivers where Alerts::reload applies them, 0315 decides when old senders are dropped.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: TASK-0320 (src/app/alerting.rs), TASK-0321 (src/app.rs), TASK-0323 (src/app.rs)

Branch: code-review/TASK-0319
Worktree: /Users/rsvaleri/projects/.wave-TASK-0319

<!-- SECTION:NOTES:END -->
