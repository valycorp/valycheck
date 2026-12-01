---
id: TASK-0083
title: 'CONC-8: alerting::forward drops lagged scheduler events, losing transitions that should fire or resolve alerts'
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
  - src/app/alerting.rs
  - src/scheduler.rs
priority: high
ordinal: 1000
dedup_key: 'CONC-8:src/app/alerting.rs:forward'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/app/alerting.rs:327-330`, `src/scheduler.rs:254`

**What**: `forward` reads the scheduler's `broadcast` channel (capacity `EVENT_CAPACITY = 1024`, shared with every `Beat` and `State` event) and awaits a store read plus a dispatcher send per transition. On `RecvError::Lagged(missed)` it logs a warning and continues. Any `Transition` or `State { Paused | Maintenance }` among the missed events is gone: the alert is never fired, or an open alert is never resolved, and nothing resynchronizes from the stored health. `scheduler::log_transitions` (`src/scheduler.rs:254`) ignores `Lagged` without logging at all.

**Why it matters**: The channel is the only path from a health change to a notification. A burst of beats while the store or dispatcher is slow (the very moment many monitors go down) silently drops alerts while the process reports healthy.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 After Lagged, forward resynchronizes alerting from the source of truth (stored monitor health vs open alerts), or transitions travel on a channel that cannot drop them (bounded mpsc with backpressure)
- [x] #2 The number of missed events is recorded as a metric
- [x] #3 log_transitions logs a Lagged gap
- [x] #4 A test overflows the channel and shows the down alert still fires

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.01; parent link cleared at triage so the finding can join a wave.

Fixed in wave TASK-0152: on Lagged the forwarder counts the gap in valycheck_alerting_missed_events_total and resynchronizes from the store (stored Down without an open alert fires; open alert not Down resolves). The dispatcher ignores duplicate fires/resolves, so racing transitions are harmless. log_transitions logs its own Lagged gaps.

<!-- SECTION:NOTES:END -->
