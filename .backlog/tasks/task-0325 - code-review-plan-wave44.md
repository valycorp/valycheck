---
id: TASK-0325
title: 'code-review-plan-wave44'
status: Done
assignee: []
created_date: '2026-12-06 15:57'
updated_date: '2026-12-06 16:03'
labels:
  - code-review-wave
dependencies:
  - TASK-0324
modified_files:
  - crates/store/migrations/0003_auth.sql
  - crates/store/src/admin.rs
  - crates/store/src/lib.rs
  - crates/store/src/test_support.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
code-review-plan-wave44
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
Make the SQLite admin password-hash CHECK case-sensitive like the store and Postgres, via a new migration (applied migrations are checksummed).
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: none

Branch: code-review/TASK-0325
Worktree: /Users/rsvaleri/projects/.wave-TASK-0325

<!-- SECTION:NOTES:END -->
