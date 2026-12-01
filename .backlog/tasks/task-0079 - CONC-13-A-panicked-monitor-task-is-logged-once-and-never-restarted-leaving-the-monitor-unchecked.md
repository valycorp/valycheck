---
id: TASK-0079
title: 'CONC-13: A panicked monitor task is logged once and never restarted, leaving the monitor unchecked'
status: To Do
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:06'
labels:
  - code-review-rust
  - concurrency
dependencies: []
parent_task_id: 'TASK-0152'
modified_files:
  - src/scheduler.rs
priority: high
ordinal: 1000
dedup_key: 'CONC-13:src/scheduler.rs:Scheduler::run'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/scheduler.rs:359`

**What**: `Scheduler::run` handles `Some(Err(e)) = self.tasks.join_next()` by logging `monitor task failed: {e}` and continuing. The failed monitor's entry stays in `self.running` and its push inbox stays open in `Pushes`, no task is started again, no `Event` is published and the log line does not name the monitor or say whether the `JoinError` was a panic. The monitor keeps its last stored health and is not checked again until a restart command, a reload that changes it, or a process restart. For a push monitor, pushes are still accepted (the inbox sender is alive) and dropped once the buffer fills.

**Why it matters**: A panic in one check run (the checks crates parse network input) silently turns a monitor off while the dashboard shows its last health, which is the failure an uptime monitor exists to catch.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 A monitor task that ends with a JoinError is restarted (with a backoff) or its monitor is moved to a visible failed state with an Event published
- [ ] #2 The log entry names the monitor as a field and distinguishes a panic from a cancellation
- [ ] #3 The stale Running entry and push inbox are removed or replaced
- [ ] #4 A test with a panicking Runner shows the monitor being checked again or reported
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.01; parent link cleared at triage so the finding can join a wave.
<!-- SECTION:NOTES:END -->
