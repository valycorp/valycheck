---
id: TASK-0077
title: 'CONC-13: Background tasks in app::run are joined only at shutdown, so a dead dispatcher, forwarder or scheduler goes unnoticed'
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
  - src/backup.rs
priority: high
ordinal: 1000
dedup_key: 'CONC-13:src/app.rs:run'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/app.rs:59`, `src/app.rs:61-76`, `src/app.rs:79-93`, `src/backup.rs:131`

**What**: `run` spawns the scheduler supervisor, the alert forwarder, the dispatcher, the upkeep job and the reloader, but the `select!` at `src/app.rs:79-83` only watches SIGINT, SIGTERM and the web server. Their `JoinHandle`s are awaited only after `shutdown.cancel()` (`src/app.rs:89-93`). If any of them panics or returns early while running (for example `alerting::forward` returns silently when the dispatcher has stopped, `src/app/alerting.rs:333-335`), nothing observes it: the web UI keeps serving while checks or alerts have stopped. Two handles are dropped outright: `tokio::spawn(scheduler::log_transitions(..))` (`src/app.rs:59`) and the scheduled backup job (`src/backup.rs:131`), which is also not joined before `store.close()`. On the shutdown path the joins are chained with `?` (`src/app.rs:89-93`), so the first `JoinError` returns early and skips the remaining joins, `store.close()` and the web server's own result.

**Why it matters**: An uptime monitor whose dispatcher or scheduler task has died looks healthy and alerts nobody. The release profile uses the default `panic = "unwind"`, so a task panic does not take the process down.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A background task (supervisor, forwarder, dispatcher, upkeep, reloader, backup) that ends or panics before shutdown is detected by run, logged with is_panic/is_cancelled distinguished, and stops the process with a failure exit (or is restarted)
- [x] #2 The scheduled backup task is joined before store.close()
- [x] #3 On shutdown every task is joined and the store closed even when one join returns a JoinError
- [x] #4 A test covers a background task ending early

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.01; parent link cleared at triage so the finding can join a wave.

Fixed in wave TASK-0152: app::run now holds every background task (web server, scheduler, alert dispatcher and forwarder, transition log, upkeep, scheduled backups, reloader) in app::tasks::Tasks (a named JoinSet). A task ending before shutdown is logged (panic and cancellation told apart) and makes run return an error; at shutdown every task is joined past failures before store.close(). backup::spawn became backup::job so the backup task is joined too.

<!-- SECTION:NOTES:END -->
