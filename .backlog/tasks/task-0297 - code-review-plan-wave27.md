---
id: TASK-0297
title: 'code-review-plan-wave27'
status: Done
assignee: []
created_date: '2026-12-05 20:30'
updated_date: '2026-12-06 08:34'
labels:
  - code-review-wave
dependencies:
  - TASK-0242
  - TASK-0246
  - TASK-0247
  - TASK-0254
modified_files:
  - src/app.rs
  - src/app/tasks.rs
  - src/backup.rs
  - src/config.rs
  - src/main.rs
  - tests/cli.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Root binary: startup, shutdown and module wiring
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
Startup failures go to stderr before the log subscriber is built and to stdout after it (TASK-0242). ConfigError::Read prints its source and also returns it from source() (TASK-0246). config, app and backup import each other in cycles (TASK-0247). The shutdown supervisor's failure paths are not tested (TASK-0254).
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: TASK-0298 (src/backup.rs, tests/cli.rs); TASK-0299 (src/config.rs)

Branch: code-review/TASK-0297
Worktree: /Users/rsvaleri/projects/.wave-TASK-0297

<!-- SECTION:NOTES:END -->
