---
id: TASK-0035
title: 'notify: Alert model, routes, receivers config'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 09:20'
labels:
  - phase-3
  - notify
dependencies:
  - TASK-0014
  - TASK-0022
parent_task_id: 'TASK-0004'
modified_files:
  - crates/notify/src/lib.rs
  - crates/notify/src/route.rs
  - src/config.rs
priority: high
ordinal: 1000
dedup_key: 'plan-p3-model'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
In `crates/notify`: `Alert { labels, annotations, state: Firing|Resolved, started_at, ended_at, fingerprint }` from a core `Transition` + monitor labels (`alertname`, `monitor`, `kind`). Route tree: label matchers (=, !=, =~ optional), first match wins, `continue = true`, `group_by`, `group_wait`, `group_interval`, `repeat`. `enum Receiver { Email, Webhook, Alertmanager }` config types. Extend `valycheck.toml` parsing for `[[receiver]]`/`[[route]]` with validation (route references an existing receiver, durations sane).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 The plan's TOML example (receiver + route) parses and validates
- [ ] #2 Route matching table tests incl. continue and default route
- [ ] #3 Fingerprint stable across restarts
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
From TASK-0014 (PR #8): a Transition is any change between Up, Pending and Down (Pending attempt increments are not). Alerts should fire on a transition to Down and resolve on one from Down; Up->Pending->Up must not notify.

From CodeRabbit on PR #8 (declined there as out of scope for core::step): when a monitor is Down with an open alert and then enters Maintenance or Paused, step emits no Transition, and leaving restarts it from Up, so the open alert would never resolve. The alerting side must reconcile: resolve (or suppress) open alerts when a monitor enters Maintenance/Paused or is removed.

<!-- SECTION:NOTES:END -->
