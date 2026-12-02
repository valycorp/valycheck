---
id: TASK-0180
title: 'code-review-plan-wave14'
status: Done
assignee: []
created_date: '2026-12-02 20:20'
updated_date: '2026-12-02 20:24'
labels:
  - code-review-wave
dependencies:
  - TASK-0164
  - TASK-0177
  - TASK-0178
modified_files:
  - crates/web/src/lib.rs
  - crates/web/src/status.rs
  - plans/PLAN.md
  - crates/notify/src/email.rs
  - crates/store/src/monitors.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
code-review-plan-wave14
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
Follow-ups from the 2026-12-02 run: record the user's keep-unframeable decision for status pages in plans/PLAN.md (0164), stop lettre keeping an unwiped SMTP password copy or record why it is accepted (0177), and rewrite legacy JSON pointers in stored check_json once so the read path can be strict again (0178).
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: none

Branch: code-review/TASK-0180
Worktree: /Users/rsvaleri/projects/.wave-TASK-0180

<!-- SECTION:NOTES:END -->
