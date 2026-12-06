---
id: TASK-0309
title: 'CL-3: A UI monitor is stored Paused before its task has stopped, so a beat in flight can overwrite the pause'
status: Done
assignee: []
created_date: '2026-12-06 08:23'
updated_date: '2026-12-06 15:13'
labels:
  - code-review-rust
  - cognitive-load
dependencies: []
parent_task_id: 'TASK-0320'
modified_files:
  - crates/web/src/manage.rs
  - src/control.rs
priority: medium
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/manage.rs:294-307` (`set_health`)

**What**: `set_health` (the pause endpoint, and the move into or out of maintenance) stores the new health with `store.set_state` and only then queues `Command::Restart`. The supervisor applies the restart later, and its `stop` waits for the old task to end first. Between the write and that stop the task is still running: a check that is already storing its beat lands after the write, and `Store::append_beat` makes the beat's health the current one. The restarted task then restores from that beat's health and runs checks from it. The pause is lost, as it was for a file monitor that left the config (TASK-0240), which wave TASK-0296 fixed for the file-monitor path with `Command::Pause`: stop the task, then store the state.

**Why it matters**: Pausing is the operator's switch for a monitor that is down or off for maintenance. A pause that is silently undone on a beat brings back the checks and alerts they switched off. `set_health` runs on every pause, resume and maintenance move from the UI, so the window is hit in ordinary use; it grows with the store's write latency.

**Origin**: discovered during TASK-0296 while fixing TASK-0240; outside that wave's files.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A UI monitor that is paused (or moved into or out of maintenance) is stored with its new health only once its task has stopped, or the restart carries the health and the supervisor writes it after the stop, as Command::Pause does for a file monitor
- [x] #2 A test pauses a UI monitor whose task stores a beat while the pause is being applied and asserts the stored state is the paused one afterwards and that the restarted task runs no check

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Fixed in wave TASK-0320. MonitorControl gained `pause`: the binary's Handle sends Command::Pause (stop the task, then store Paused, the mechanism TASK-0296 added for file monitors) and then Command::Restart, which starts the monitor from the stored pause. set_health still stores the health at once (so the next page and a stopped scheduler see it) and, for a pause, calls control.pause instead of restart; a resume keeps restart, as a paused task stores no beat. The maintenance move named in AC1 does not go through set_health (only pause/resume do). Test: scheduler::tests::a_ui_monitor_is_paused_once_its_task_has_stopped (beat held in flight while the UI pause is applied; stored state is Paused, writes are beat then pause, the restart publishes Paused and stores no beat for a later push). Command::Pause doc and its log line updated to cover UI pauses (src/scheduler.rs); trait in crates/web/src/control.rs.
<!-- SECTION:NOTES:END -->
