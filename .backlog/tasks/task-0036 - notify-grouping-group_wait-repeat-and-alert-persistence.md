---
id: TASK-0036
title: 'notify: grouping, group_wait, repeat and alert persistence'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
labels:
  - phase-3
  - notify
  - store
dependencies:
  - TASK-0035
  - TASK-0020
parent_task_id: 'TASK-0004'
modified_files:
  - crates/notify/src/dispatch.rs
  - crates/store/migrations
priority: high
ordinal: 1000
dedup_key: 'plan-p3-dispatch'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Dispatcher task: aggregates alerts into groups per route/group_by, waits group_wait, sends on change, re-sends every `repeat` while firing, sends resolved once. Persist alerts + notification log (send history, success/error) in the store so restarts do not re-notify. Receiver sending is a trait so tests use a recording fake.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 tokio::time::pause tests: fires once, resolves once, repeats on schedule, grouped alerts batch
- [ ] #2 Restart does not duplicate sends
<!-- AC:END -->
