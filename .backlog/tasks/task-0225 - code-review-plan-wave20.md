---
id: TASK-0225
title: 'code-review-plan-wave20'
status: Done
assignee: []
created_date: '2026-12-05 10:16'
updated_date: '2026-12-05 10:23'
labels:
  - code-review-wave
dependencies:
  - TASK-0198
  - TASK-0215
  - TASK-0216
  - TASK-0220
modified_files:
  - crates/checks/src/endpoint.rs
  - crates/web/src/lib.rs
  - crates/web/src/auth/totp.rs
  - crates/web/src/auth/second_factor.rs
  - src/config.rs
priority: medium
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
code-review-plan-wave20
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
secret hygiene: tokens, passwords and TOTP keys kept out of Debug output, error messages and unzeroized copies
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: none

Branch: code-review/TASK-0225
Worktree: /Users/rsvaleri/projects/.wave-TASK-0225

<!-- SECTION:NOTES:END -->
