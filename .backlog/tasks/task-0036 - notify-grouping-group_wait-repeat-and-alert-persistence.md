---
id: TASK-0036
title: 'notify: grouping, group_wait, repeat and alert persistence'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 12:21'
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
- [x] #1 tokio::time::pause tests: fires once, resolves once, repeats on schedule, grouped alerts batch
- [x] #2 Restart does not duplicate sends

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
From TASK-0035: alerts come from valycheck_notify::on_transition(monitor, transition, open_alert); persist by Alert::fingerprint() (Fingerprint::get() is a u64, Display is 16 hex digits). Group key = route.path() + values of route.group_by(); timings in route.timing(). Reconcile open alerts when a monitor enters Maintenance/Paused or is removed by calling Alert::resolve(at) (step emits no Transition then).

From TASK-0033: RESERVED_LABELS and MIN_INTERVAL now live in valycheck_core (Monitor::check_rules). notify::RESERVED_LABELS is still its own copy, held equal by a test in src/config/tests.rs; notify can re-export core's instead.
Done in crates/notify/src/dispatch.rs (task, traits AlertStore/Notifier, Clock, DispatchHandle) + group.rs (pure grouping and Alertmanager's needs_update dedup) + store migration 0004 (alerts, notifications) and crates/store/src/alerts.rs. Deviations: grouping lives in notify (not core) next to the TASK-0035 alert model; sends run sequentially in the dispatcher task; Notification.alerts are ordered by start time; the notification log is never pruned yet (a retention job could drop rows older than the longest repeat). Hook for maintenance/paused/removed monitors: DispatchHandle::resolve(&MonitorId, at).

<!-- SECTION:NOTES:END -->
