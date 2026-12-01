---
id: TASK-0081
title: 'CONC-14: Shutdown drain in app::run is unbounded and a second signal is ignored'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:20'
labels:
  - code-review-rust
  - concurrency
dependencies: []
parent_task_id: 'TASK-0152'
modified_files:
  - src/app.rs
  - src/scheduler.rs
priority: medium
ordinal: 1000
dedup_key: 'CONC-14:src/app.rs:run'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/app.rs:84-94`, `src/scheduler.rs:363`, `src/scheduler.rs:401`

**What**: After `shutdown.cancel()`, `run` awaits the web server, supervisor, reloader, upkeep, forwarder and dispatcher with no deadline, then `store.close()`. The `interrupt` and `terminate` streams stay registered but are no longer polled, so a second SIGINT or SIGTERM during the drain is swallowed. `run` is under `#[tokio::main]`, so there is no owned runtime to call `shutdown_timeout` on. Inside the scheduler, `Scheduler::stop` awaits `running.done` and the final `join_next` loop waits for every monitor task, also unbounded; a monitor task inside `Shared::record` is awaiting a store write that is not raced against cancellation.

**Why it matters**: One stuck task (a long-lived SSE connection, a hung store write, a slow receiver flush) turns SIGTERM into a hang that ends with the orchestrator's SIGKILL, skipping `store.close()`; an operator pressing Ctrl-C again gets no effect.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The drain after shutdown.cancel() is wrapped in a timeout sized below the usual 30s grace period, after which remaining tasks are aborted and the store is closed
- [x] #2 A second SIGINT or SIGTERM during the drain ends it immediately
- [x] #3 The deadline is a named constant with its rationale

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.01; parent link cleared at triage so the finding can join a wave.

Fixed in wave TASK-0152: the drain is bounded by app::tasks::DRAIN_DEADLINE (8s, under Docker 10s / Kubernetes 30s); SIGINT/SIGTERM streams stay registered so a second signal cuts the drain; remaining tasks are aborted and the store closed. The scheduler inner joins are bounded by aborting the supervisor task (its JoinSet drop aborts monitor tasks).

<!-- SECTION:NOTES:END -->
