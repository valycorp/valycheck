---
id: TASK-0236
title: 'CONC-8: Alert forwarder drops a transition when the monitor cannot be read from the store, with no resync'
status: Done
assignee: []
created_date: '2026-12-05 20:07'
updated_date: '2026-12-06 08:22'
labels:
  - code-review-rust
  - concurrency
dependencies: []
parent_task_id: 'TASK-0296'
modified_files:
  - src/app/alerting.rs
priority: high
ordinal: 1000
dedup_key: 'CONC-8:src/app/alerting.rs:Forwarder::hand'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/app/alerting.rs:381-384` (`Forwarder::hand`)

**What**: `Forwarder::hand` reads a transition's monitor from the store before handing the transition to the dispatcher. When `store.monitor(&monitor)` returns `Err`, it logs `transition not alerted` and returns `Ok(())`: the transition is dropped and the loop carries on. Only `RecvError::Lagged` leads to `Forwarder::resync` (`src/app/alerting.rs:355-362`), whose own doc says a lost transition would leave an alert unfired or unresolved. A store error loses the transition just the same and nothing resynchronizes; nothing is counted either, unlike the lag path's `record_missed_events`.

**Why it matters**: A monitor that goes down while one store read fails (a busy or locked SQLite file, a Postgres blip) stores its Down beat but never fires an alert: there is no further transition while it stays down, and the Up transition when it recovers resolves nothing. Its outage is silent until it fails a second time. Same loss as TASK-0083 fixed for lag, through another door.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A transition that cannot be handed on because the store could not be read is not dropped: it is retried with a bounded backoff, or followed by a resync that is retried until it succeeds, and a loss that still happens is counted in `valycheck_alerting_missed_events_total`
- [x] #2 A test covers a store read failure on the transition path and asserts that a monitor stored down still ends with an open alert

<!-- AC:END -->
