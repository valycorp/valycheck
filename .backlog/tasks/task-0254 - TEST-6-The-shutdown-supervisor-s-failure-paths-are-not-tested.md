---
id: TASK-0254
title: 'TEST-6: The shutdown supervisor''s failure paths are not tested'
status: Done
assignee: []
created_date: '2026-12-05 20:08'
updated_date: '2026-12-06 08:28'
labels:
  - code-review-rust
  - test
dependencies: []
parent_task_id: 'TASK-0297'
modified_files:
  - src/app.rs
  - src/app/tasks.rs
priority: medium
ordinal: 1000
dedup_key: 'TEST-6:src/app.rs:stop'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/app.rs:138-167` (`stop`); `src/app/tasks.rs:13` (`DRAIN_DEADLINE`)

**What**: `stop` has four outcomes: a signal followed by a clean drain; a signal followed by a drain cut short by a second signal; a signal followed by a drain cut short by `DRAIN_DEADLINE`; and a task that ends on its own before any signal. Only the first is exercised, by `Valycheck::stop` in `tests/e2e/harness.rs:149-154` (SIGTERM, exit code 0). Nothing checks that a second signal or the deadline aborts the remaining tasks, that the deadline is logged, or that `run` returns the early task's failure and so exits non-zero. `Tasks::drain` and `Tasks::abort` are tested on their own; the choice between them is not.

**Why it matters**: This function is the process's contract with systemd and containers: stop inside the grace period, and fail loudly when a background task dies. It was rewritten for TASK-0077 and TASK-0081, and the new branches shipped without a test, so a regression in them (a deadline that never fires, an early failure answered with exit code 0) shows up only in a production shutdown.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A test of `stop` with a task that fails during the drain after a signal returns that failure
- [x] #2 A test under `tokio::time::pause()` with a task that never ends asserts that `stop` aborts it at `DRAIN_DEADLINE` and logs the deadline
- [x] #3 A test with a task that ends on its own before any signal asserts that `stop` returns its failure and that every other task is joined or aborted
- [x] #4 The second-signal path is reached from a test (the next-signal future is injectable, or the test raises a real signal) and is asserted to abort the rest

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
src/app.rs: `stop` takes any `NextSignal` (a private trait; `Signals` is the process one and the test feeds its own), so all four paths are unit tests there: a task failing during the drain after a signal; a never-ending task aborted exactly at DRAIN_DEADLINE under paused time with the deadline warning captured through a test log writer; an early-ending task failing the stop with the others joined; a second signal aborting the rest before the deadline. Both abort tests fail against a mutant that skips `tasks.abort()`, and the deadline test fails against a mutant that changes the warning.
<!-- SECTION:NOTES:END -->
