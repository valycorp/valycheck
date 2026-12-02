---
id: TASK-0174
title: 'code-review-plan-wave11'
status: Done
assignee: []
created_date: '2026-12-02 19:53'
updated_date: '2026-12-02 20:08'
labels:
  - code-review-wave
dependencies:
  - TASK-0165
  - TASK-0167
  - TASK-0168
  - TASK-0172
modified_files:
  - crates/store/src/monitors.rs
  - crates/core/src/assertion.rs
  - crates/store/src/error.rs
  - crates/web/src/manage.rs
  - crates/store/src/tokens.rs
  - crates/store/src/beats.rs
  - crates/store/src/rollup.rs
  - crates/store/src/database.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
code-review-plan-wave11
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
Store follow-ups from the 2026-12-01 run: migrate or isolate stored JSON pointers that no longer parse (0165), typed NameTaken for insert/update_monitor (0167), define the remaining decoder column lists once (0168), assert_matches! in database.rs tests (0172). 0165/0167/0168 all touch monitors.rs, so they land together.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: none

Branch: code-review/TASK-0174
Worktree: /Users/rsvaleri/projects/.wave-TASK-0174

<!-- SECTION:NOTES:END -->
