---
id: TASK-0248
title: 'ASYNC-5: Resync and the file-monitor sync read the store once per monitor, serially'
status: Done
assignee: []
created_date: '2026-12-05 20:08'
updated_date: '2026-12-06 08:22'
labels:
  - code-review-rust
  - async
dependencies: []
parent_task_id: 'TASK-0296'
modified_files:
  - src/app/alerting.rs
  - src/scheduler.rs
priority: low
ordinal: 1000
dedup_key: 'ASYNC-5:src/app/alerting.rs:Forwarder::resync'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/app/alerting.rs:400-416` (`Forwarder::resync`); `src/scheduler.rs:656-664` (`sync_at_startup`); `src/scheduler.rs:678-703` (`sync_file_monitors`)

**What**: `resync` lists the monitors and then awaits `store.state(&monitor.id)` for each one in turn: N+1 round trips. `sync_at_startup` does the same to find the paused file monitors. `sync_file_monitors` awaits `upsert_file_monitor` and then `state` (and `set_state`) for each added monitor, and `set_state` for each removed one, in sequence. Each read depends on nothing but its own monitor id.

**Why it matters**: `resync` runs exactly when alerting has fallen behind, so its duration is more events piling up behind it: with N monitors, N+1 round trips pass before the first missed alert is corrected. The two sync functions delay start and reload the same way.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `Forwarder::resync` no longer awaits one store read per monitor in sequence: one query returns the health of every monitor, or the reads run concurrently under a fixed limit (the dispatch calls may stay ordered)
- [x] #2 `sync_at_startup` and `sync_file_monitors` read the states they need without one awaited query per monitor

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Fixed in wave TASK-0296: one query, Store::states (crates/store/src/beats.rs), read through Repo::states, replaces the per-monitor reads in Forwarder::resync, sync_at_startup and sync_file_monitors; resync's three reads run under tokio::join!.
<!-- SECTION:NOTES:END -->
