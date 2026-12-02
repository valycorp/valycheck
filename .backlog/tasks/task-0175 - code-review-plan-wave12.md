---
id: TASK-0175
title: 'code-review-plan-wave12'
status: Done
assignee: []
created_date: '2026-12-02 19:53'
updated_date: '2026-12-02 20:02'
labels:
  - code-review-wave
dependencies:
  - TASK-0169
  - TASK-0170
modified_files:
  - crates/notify/src/secret.rs
  - crates/notify/src/email.rs
  - crates/notify/src/route.rs
  - crates/notify/src/maintenance.rs
  - crates/web/src/maintenance.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
code-review-plan-wave12
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
Notify follow-ups from wave5 (TASK-0157): zeroize the Secret type on drop (0169) and give Matcher::from_str a typed error carried by WindowError (0170).
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: none

Branch: code-review/TASK-0175
Worktree: /Users/rsvaleri/projects/.wave-TASK-0175

<!-- SECTION:NOTES:END -->
