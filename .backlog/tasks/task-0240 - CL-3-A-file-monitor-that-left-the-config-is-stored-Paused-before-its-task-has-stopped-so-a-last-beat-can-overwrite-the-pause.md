---
id: TASK-0240
title: 'CL-3: A file monitor that left the config is stored Paused before its task has stopped, so a last beat can overwrite the pause'
status: Done
assignee: []
created_date: '2026-12-05 20:07'
updated_date: '2026-12-06 08:22'
labels:
  - code-review-rust
  - cognitive-load
dependencies: []
parent_task_id: 'TASK-0296'
modified_files:
  - src/scheduler.rs
priority: low
ordinal: 1000
dedup_key: 'CL-3:src/scheduler.rs:sync_file_monitors'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/scheduler.rs:698-703` and `src/scheduler.rs:738-743` (`sync_file_monitors`, `reload`)

**What**: On SIGHUP, `sync_file_monitors` runs `store.set_state(&id, Health::Paused)` for each removed monitor. Only afterwards does `reload` send the `Command::Remove`s, which the supervisor handles later by cancelling the task. Between the two the monitor's task is still running; if it stores a beat in that window, `Store::append_beat` makes the beat's health the current one and the `Paused` state is lost. The monitor then has no task and is stored Up or Down. The `Nothing runs yet` comment in `sync_at_startup` holds for its own call of this function, not for the SIGHUP one. The state is repaired only at the next start, or when the name returns to the file.

**Why it matters**: A monitor that is gone from the file shows as up (or down, with its last reason) in the UI and in `/metrics/monitors` with nothing checking it, for as long as the process runs. The window is small for one monitor and grows with the monitors removed in one reload, since each `set_state` and each command is awaited in turn.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A removed file monitor is stored `Paused` only once its task has stopped: the `Remove` command is sent and applied first (the supervisor's `stop` already waits for the task to end) and the state is written after, or the supervisor writes it as it stops the task
- [x] #2 A reload test removes a monitor whose task stores a beat while the reload is being applied and asserts the stored state is `Paused` afterwards

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Fixed in wave TASK-0296: a file monitor that left the config now comes back as Command::Pause, which stops the task (the supervisor's stop waits for it to end) and only then stores Paused. sync_at_startup stores the pause itself, nothing running yet. The Repo trait gained set_state for the supervisor to write it.
<!-- SECTION:NOTES:END -->
