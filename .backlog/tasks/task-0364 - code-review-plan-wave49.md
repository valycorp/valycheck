---
id: TASK-0364
title: 'code-review-plan-wave49'
status: Done
assignee: []
created_date: '2026-12-12 17:47'
updated_date: '2026-12-12 23:37'
labels:
  - code-review-wave
dependencies:
  - TASK-0350
  - TASK-0351
  - TASK-0352
  - TASK-0353
  - TASK-0354
modified_files:
  - crates/web/src/sse.rs
  - crates/web/src/auth/second_factor.rs
  - crates/web/src/manage.rs
  - crates/web/src/status.rs
  - src/config.rs
  - crates/web/src/badge.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
code-review-plan-wave49
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
valycheck-web: no-store on secret pages, badge caching, LiveRows poison, StatusPage invariants
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: TASK-0365 (crates/web/src/manage.rs, src/config.rs)

Branch: code-review/TASK-0364
Worktree: /Users/rsvaleri/projects/.wave-TASK-0364

<!-- SECTION:NOTES:END -->
