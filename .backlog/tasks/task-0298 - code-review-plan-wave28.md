---
id: TASK-0298
title: 'code-review-plan-wave28'
status: Done
assignee: []
created_date: '2026-12-05 20:30'
updated_date: '2026-12-06 01:10'
labels:
  - code-review-wave
dependencies:
  - TASK-0251
  - TASK-0252
  - TASK-0253
modified_files:
  - src/backup.rs
  - tests/cli.rs
  - tests/e2e/binary.rs
  - tests/e2e/kinds.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Root integration tests: end-to-end and CLI
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
ping_monitor passes without asserting when the environment permits no ICMP socket (TASK-0251). The example config is run end to end against the public internet and the host Docker socket (TASK-0252). valycheck backup is documented but never run as a command (TASK-0253).
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: TASK-0297 (src/backup.rs, tests/cli.rs)

Branch: code-review/TASK-0298
Worktree: /Users/rsvaleri/projects/.wave-TASK-0298

<!-- SECTION:NOTES:END -->
