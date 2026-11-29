---
id: TASK-0023
title: 'binary: scheduler supervisor'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 11:04'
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
- [x] #1 Tests with tokio::time::pause and a fake runner: interval honoured, restart picks up new config, shutdown drains
- [x] #2 Transitions published exactly once per state change

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
From TASK-0022 (PR #7): SIGHUP is not wired. config::reload() and the pure diff() exist; this task must install the SIGHUP handler, call reload, apply the diff (Add/Restart/Remove) and log reload errors.

Implemented in src/scheduler.rs (tests in src/scheduler/tests.rs), minimal wiring in src/main.rs. Deviations and handoffs:
- Storage is injected too: a small Repo trait (monitors, monitor, state, append_beat) implemented for Store. Reason: sqlx-sqlite runs queries on its own std thread, so under tokio::time::pause the runtime looks idle while a query runs and the clock auto-advances (pool acquire timeouts could fire); tests use an in-memory Repo instead. Runner is a trait too; Checks is the real one.
- Command::Add(Monitor) carries the monitor (it must already be stored); Restart(id) re-reads the monitor from the store (gone means stop); Remove(id) stops it. Stop waits for the task to end so an in-flight beat is stored before the restarted task restores health.
- Events: State { monitor, health } when a task starts (restored health), Beat(beat), Transition { monitor, transition } right after its beat. A failed append_beat is logged and the health still advances and is published.
- Push monitors never call the runner: watch() waits on the cancel token at the marked placeholder (TASK-0025 replaces it). A monitor whose restored health is Paused runs no checks either.
- First tick is a random fraction (1/1024 steps) of the interval; missed ticks are delayed.
- SIGHUP: scheduler::reload calls config::reload, upserts added/changed file monitors, marks removed ones Paused in the store (row, beats and rollups kept; superseded the earlier delete-with-history behaviour), sets a returning one back to Up, then sends Add/Restart/Remove; errors are logged and the running config is kept. Startup (scheduler::sync_at_startup) applies config::diff(stored monitors minus Paused file monitors, file monitors) the same way before the scheduler starts, so a monitor that returns unchanged is revived.
- Logging: added tracing + tracing-subscriber (fmt, env-filter), initialised from VALYCHECK_LOG in main. main.rs logs transitions via scheduler::log_transitions until notify exists.
- Gates: ops verify and ops test pass; every ops qa leg passes except ops deps, which fails in the worktree with the known quirk (cargo machete loads the main checkout's Cargo.toml, which lacks tracing); cargo deny check passes locally.

<!-- SECTION:NOTES:END -->
