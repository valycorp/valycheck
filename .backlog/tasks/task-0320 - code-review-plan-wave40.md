---
id: TASK-0320
title: 'code-review-plan-wave40'
status: Done
assignee: []
created_date: '2026-12-06 15:05'
updated_date: '2026-12-06 15:15'
labels:
  - code-review-wave
dependencies:
  - TASK-0309
  - TASK-0310
modified_files:
  - crates/web/src/manage.rs
  - src/control.rs
  - src/app/alerting.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
code-review-plan-wave40
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
State changes lost to a race or a transient store failure: a UI pause overwritten by an in-flight beat (0309), and an alert resync that gives up without retry when the store is briefly unreadable (0310).
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: TASK-0319 (src/app/alerting.rs)

Branch: code-review/TASK-0320
Worktree: /Users/rsvaleri/projects/.wave-TASK-0320

<!-- SECTION:NOTES:END -->
