---
id: TASK-0023
title: 'binary: scheduler supervisor'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-28 22:36'
labels:
  - phase-1
  - scheduler
dependencies:
  - TASK-0014
  - TASK-0020
  - TASK-0022
parent_task_id: 'TASK-0002'
modified_files:
  - src/scheduler.rs
priority: high
ordinal: 1000
dedup_key: 'plan-p1-sched'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Supervisor with `JoinSet` + `CancellationToken`; one tokio task per monitor: `loop { tick; outcome = run(check); store.append; step; publish }`. Check runner injected (trait/closure) so tests can fake outcomes without the network. `Command::{Restart(id), Remove(id), Add}` over mpsc (used by UI edits and config reload). `broadcast` channel of beat/state/transition events for SSE and notify. Restore Health from store on start. Graceful shutdown on SIGINT/SIGTERM. Jitter first tick to avoid thundering herd.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Tests with tokio::time::pause and a fake runner: interval honoured, restart picks up new config, shutdown drains
- [ ] #2 Transitions published exactly once per state change
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
From TASK-0022 (PR #7): SIGHUP is not wired. config::reload() and the pure diff() exist; this task must install the SIGHUP handler, call reload, apply the diff (Add/Restart/Remove) and log reload errors.
<!-- SECTION:NOTES:END -->
