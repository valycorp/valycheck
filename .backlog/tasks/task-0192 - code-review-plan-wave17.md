---
id: TASK-0192
title: 'code-review-plan-wave17'
status: Done
assignee: []
created_date: '2026-12-02 22:24'
updated_date: '2026-12-02 22:31'
labels:
  - code-review-wave
dependencies:
  - TASK-0185
  - TASK-0186
  - TASK-0187
modified_files:
  - src/admin.rs
  - crates/core/src/check.rs
  - crates/notify/src/receiver.rs
  - crates/notify/src/alertmanager.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
code-review-plan-wave17
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
Secret and input hardening at the edges: no password echo in admin set-password, reject weak push tokens at config load, reject Alertmanager URLs with query/fragment at load.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: none

Branch: code-review/TASK-0192
Worktree: /Users/rsvaleri/projects/.wave-TASK-0192

<!-- SECTION:NOTES:END -->
