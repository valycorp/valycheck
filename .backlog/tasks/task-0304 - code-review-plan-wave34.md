---
id: TASK-0304
title: 'code-review-plan-wave34'
status: Done
assignee: []
created_date: '2026-12-05 20:30'
updated_date: '2026-12-06 08:56'
labels:
  - code-review-wave
dependencies:
  - TASK-0255
  - TASK-0261
  - TASK-0262
  - TASK-0263
modified_files:
  - crates/notify/src/alert.rs
  - crates/notify/src/alertmanager.rs
  - crates/notify/src/dispatch.rs
  - crates/notify/src/dispatch/fake.rs
  - crates/notify/src/dispatch/tests.rs
  - crates/notify/src/email/tests.rs
  - crates/notify/src/group.rs
  - crates/notify/src/maintenance.rs
  - crates/notify/src/receiver.rs
  - crates/notify/src/route.rs
  - crates/notify/src/template.rs
  - crates/notify/src/webhook.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Notify: test coverage and shared test helpers
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
The dispatcher store-failure branches are never exercised, since both test stores always succeed (TASK-0255). Five public items have no test: Windows::iter, Windows::is_empty, IntoIterator for &Windows, Stopped Display and the effect of Alert::with_annotation (TASK-0261). The at, parse and labels helpers are copied across three to five test modules (TASK-0262). closed_port reuses a released ephemeral port, which can turn the refused-connection tests into a hang (TASK-0263).
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: TASK-0303 (crates/notify/src/alertmanager.rs, crates/notify/src/dispatch.rs, crates/notify/src/group.rs, crates/notify/src/receiver.rs, crates/notify/src/route.rs)

Branch: code-review/TASK-0304
Worktree: /Users/rsvaleri/projects/.wave-TASK-0304

<!-- SECTION:NOTES:END -->
