---
id: TASK-0161
title: 'code-review-plan-wave9'
status: Done
assignee: []
created_date: '2026-12-01 22:06'
updated_date: '2026-12-01 22:23'
labels:
  - code-review-wave
dependencies:
  - TASK-0118
  - TASK-0120
  - TASK-0125
  - TASK-0127
  - TASK-0138
  - TASK-0140
  - TASK-0142
  - TASK-0143
  - TASK-0146
  - TASK-0150
  - TASK-0151
modified_files:
  - crates/web/src/auth.rs
  - crates/web/src/auth/limiter.rs
  - crates/web/src/auth/second_factor.rs
  - crates/web/src/lib.rs
  - crates/web/src/metrics.rs
  - crates/web/src/push.rs
priority: high
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
code-review-plan-wave9
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
Grouping: valycheck-web auth and HTTP security: rate limiter, argon2 bound, constant-time compare, headers, token logging, clock injection
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: TASK-0162 (crates/web/src/lib.rs, crates/web/src/metrics.rs)

Branch: code-review/TASK-0161
Worktree: /Users/rsvaleri/projects/.wave-TASK-0161

<!-- SECTION:NOTES:END -->
