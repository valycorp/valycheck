---
id: TASK-0303
title: 'code-review-plan-wave33'
status: Done
assignee: []
created_date: '2026-12-05 20:30'
updated_date: '2026-12-06 09:49'
labels:
  - code-review-wave
dependencies:
  - TASK-0238
  - TASK-0243
  - TASK-0249
  - TASK-0257
  - TASK-0258
  - TASK-0260
modified_files:
  - crates/notify/src/alertmanager.rs
  - crates/notify/src/dispatch.rs
  - crates/notify/src/group.rs
  - crates/notify/src/lib.rs
  - crates/notify/src/receiver.rs
  - crates/notify/src/route.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Notify: dispatcher, group keys and receiver validation
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
The dispatcher flushes due groups one at a time, so a slow receiver stalls the others (TASK-0238). Group keys embed each route position, so inserting or reordering routes drops the notification log and re-sends every firing alert (TASK-0249; changes a plan decision of 2026-11-29, so record the new one in plans/PLAN.md). Groups::keys is a free function inside an impl block (TASK-0260). ends_after is documented as needing to exceed the route's repeat but nothing checks it (TASK-0243). HttpUrl checks only the URL shape, so a URL the client rejects fails at the first alert (TASK-0258). The Alertmanager notifier reads the wall clock itself instead of the dispatcher clock (TASK-0257).
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: TASK-0304 (crates/notify/src/alertmanager.rs, crates/notify/src/dispatch.rs, crates/notify/src/group.rs, crates/notify/src/receiver.rs, crates/notify/src/route.rs)

Branch: code-review/TASK-0303
Worktree: /Users/rsvaleri/projects/.wave-TASK-0303

<!-- SECTION:NOTES:END -->
