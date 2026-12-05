---
id: TASK-0221
title: 'CONC-13: Scheduler keeps running with no monitors when the stored monitors cannot be loaded'
status: Done
assignee: []
created_date: '2026-12-04 23:48'
updated_date: '2026-12-05 10:30'
labels:
  - code-review-rust
  - conc
dependencies: []
parent_task_id: 'TASK-0229'
modified_files:
  - src/scheduler.rs
priority: medium
ordinal: 1000
dedup_key: 'CONC-13:src/scheduler.rs:Scheduler::run'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/scheduler.rs:380-388`

**What**: `Scheduler::run` loads the stored monitors once at start. On `Err` it only logs `cannot load monitors` and falls into the command loop with zero monitor tasks. `run` returns `()`, and `app::run` starts it with `tasks.spawn_job("scheduler", scheduler.run())` (src/app.rs:80), the infallible form, so the failure never reaches the `Tasks` supervisor that stops the process when a task fails or ends early. Nothing retries the load.

**Why it matters**: The process stays up, `/healthz` answers and the dashboard serves the last stored health, while no check runs and no alert can fire until someone restarts it. For an uptime monitor that is the failure CONC-13 describes: a service that looks healthy and has silently stopped doing its job. A transient store error at startup (a Postgres blip between `sync_at_startup` and the scheduler's first read) is enough to trigger it.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A failure to load the stored monitors at scheduler start reaches the supervisor: `Scheduler::run` returns an error that `app::run` spawns with `Tasks::spawn` so the process stops with a named reason, or the load is retried with backoff until it succeeds or shutdown
- [x] #2 A scheduler test with a `Repo` whose `monitors()` fails asserts the chosen behaviour (error returned, or monitors started once the repo recovers)

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Scheduler::run now returns valycheck_store::Result<()> and fails when the stored monitors cannot be loaded; app::run spawns it with Tasks::spawn so the supervisor stops the process with "scheduler failed: cannot load monitors: ...". Test: monitors_that_cannot_be_loaded_end_the_scheduler_with_the_error.
<!-- SECTION:NOTES:END -->
