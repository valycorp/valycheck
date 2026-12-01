---
id: TASK-0096
title: 'TIME-6: Shared::record and the alert-resolve paths read Timestamp::now() inline instead of an injected clock'
status: To Do
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:06'
labels:
  - code-review-rust
  - time
dependencies: []
parent_task_id: 'TASK-0152'
modified_files:
  - src/scheduler.rs
  - src/control.rs
  - src/app/alerting.rs
priority: medium
ordinal: 1000
dedup_key: 'TIME-6:src/scheduler.rs:Shared::record'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/scheduler.rs:507`, `src/control.rs:67`, `src/app/alerting.rs:146`, `src/app/alerting.rs:258`, `src/app/alerting.rs:324`

**What**: `Shared::record` takes `let at = Timestamp::now();` and uses it for a decision: whether a maintenance window covers the monitor (`maintain`), plus the beat and transition timestamps. `Control::remove`, `Alerts::resolve_removed`, `forward` and `Receivers::send_test` read the wall clock the same way. `jobs::run_once` and `backup::run_once` already take `now` as a parameter, and the dispatcher is built with `valycheck_notify::Clock`, but the scheduler has no clock to inject.

**Why it matters**: The scheduler tests run under tokio's paused clock, which does not move `Timestamp::now()`; the maintenance test builds its window from the real `Timestamp::now()` (`src/scheduler/tests.rs:615`), so entering and leaving a window at a boundary cannot be tested deterministically.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 The scheduler takes a clock (the existing valycheck_notify::Clock or a Fn() -> Timestamp) and Shared::record reads it
- [ ] #2 Control::remove, forward and resolve_removed use the same injected clock
- [ ] #3 A scheduler test drives a monitor into and out of a maintenance window with a fixed clock
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.01; parent link cleared at triage so the finding can join a wave.
<!-- SECTION:NOTES:END -->
