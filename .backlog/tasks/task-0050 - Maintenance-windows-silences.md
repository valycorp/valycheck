---
id: TASK-0050
title: 'Maintenance windows (silences)'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 16:38'
labels:
  - phase-6
  - scheduler
  - notify
dependencies:
  - TASK-0035
  - TASK-0023
  - TASK-0033
parent_task_id: 'TASK-0007'
modified_files: []
priority: medium
ordinal: 1000
dedup_key: 'plan-p6-maint'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Windows (one-off and recurring, timezone-aware with jiff) matched by labels like silences. Matching monitors report `Health::Maintenance` (no Transitions → no alerts); notify also mutes matching alerts. UI + TOML definitions.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Recurring window DST test
- [x] #2 Monitor in window produces no alert, resumes after

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
From CodeRabbit on PR #8 (declined there as out of scope for core::step): when a monitor is Down with an open alert and then enters Maintenance or Paused, step emits no Transition, and leaving restarts it from Up, so the open alert would never resolve. The alerting side must reconcile: resolve (or suppress) open alerts when a monitor enters Maintenance/Paused or is removed.

From TASK-0035: Alert::resolve(at) is the hook for resolving an open alert when a monitor enters maintenance; silences can reuse valycheck_notify::Matcher (= / != over labels, missing label = empty string).

From TASK-0036: when a monitor enters a maintenance window call valycheck_notify::DispatchHandle::resolve(&monitor_id, at) to resolve its open alert (nothing else does).

From TASK-0040: the binary already resolves open alerts on Event::State { health: Maintenance | Paused } (src/app/alerting.rs::forward), so a monitor task that starts in Maintenance gets its alert resolved with no extra wiring; muting alerts of matching labels in the dispatcher is still to do.

Done on feat/maintenance. Windows: valycheck_notify::Window/Windows (once + recurring, jiff tz, DST-tested); scheduler moves covered monitors to Maintenance at each beat (State event resolves the open alert); dispatcher mutes alerts firing in a window; [[maintenance]] in valycheck.toml (SIGHUP reload); /maintenance page lists file windows and adds/deletes one-off windows (migration 0007). Deferred: recurring windows from the UI, editing windows, pruning ended UI windows, waking a monitor exactly at a window boundary (it switches at its next beat).

<!-- SECTION:NOTES:END -->
