---
id: TASK-0051
title: 'Tags and groups in the UI'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 16:33'
labels:
  - phase-6
  - web
  - ui
dependencies:
  - TASK-0031
parent_task_id: 'TASK-0007'
modified_files: []
priority: low
ordinal: 1000
dedup_key: 'plan-p6-groups'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Labels are the tag model. Add filtering by label, grouping view, and group-level status roll-up on the list page.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Handler tests for filter/group views

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filter (repeatable label=<matcher>), group=<label> grouping and per-group roll-up on GET /. Handler tests in crates/web/src/list.rs; view tests in crates/web/src/views/monitors.rs. Roll-up is not live over SSE (rendered per page load); decision in plans/PLAN.md.
<!-- SECTION:NOTES:END -->
