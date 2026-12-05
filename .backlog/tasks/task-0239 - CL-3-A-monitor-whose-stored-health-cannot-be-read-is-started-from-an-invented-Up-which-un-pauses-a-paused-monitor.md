---
id: TASK-0239
title: 'CL-3: A monitor whose stored health cannot be read is started from an invented Up, which un-pauses a paused monitor'
status: To Do
assignee: []
created_date: '2026-12-05 20:07'
updated_date: '2026-12-05 20:30'
labels:
  - code-review-rust
  - cognitive-load
dependencies: []
parent_task_id: 'TASK-0296'
modified_files:
  - src/scheduler.rs
priority: medium
ordinal: 1000
dedup_key: 'CL-3:src/scheduler.rs:restore'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/scheduler.rs:565-573` (`restore`), used by `watch` at `src/scheduler.rs:486`

**What**: `restore` maps a failed `repo.state(id)` to `Health::Up` and logs `cannot restore health, starting up`. `watch` then runs the monitor from that invented state as if it were new. `Store::append_beat` makes a beat's health the monitor's current health, so the first check overwrites whatever was stored. A monitor the user paused (state `Paused`, read fails) is checked again and stored Up, Pending or Down: silently resumed. A monitor that was Down with retries left restarts from Up, so its next failure publishes Up to Pending to Down again and resolves and refires its alert.

**Why it matters**: The error path changes stored state the user set. Pausing is the operator's switch for a monitor that is known to be down or off for maintenance; losing it on a transient read error brings back the checks and alerts they switched off. `restore` runs on every start of a monitor task, which includes every UI pause and unpause and every SIGHUP that changes the monitor, so the path is not rare in the life of a long-running process. The log line does not say the monitor will run from Up.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 A monitor task whose stored health cannot be read runs no check from an assumed state: the read is retried with a bounded backoff until it succeeds or the task is cancelled, or the task fails and is started again after `RESTART_BACKOFF`
- [ ] #2 A scheduler test with a `Repo` whose `state()` fails once asserts that no check runs and no beat is stored before the read succeeds, and that a monitor stored `Paused` is still `Paused` afterwards
<!-- AC:END -->
