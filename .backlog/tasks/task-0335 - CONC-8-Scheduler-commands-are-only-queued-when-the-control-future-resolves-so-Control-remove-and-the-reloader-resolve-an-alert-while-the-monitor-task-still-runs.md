---
id: TASK-0335
title: 'CONC-8: Scheduler commands are only queued when the control future resolves, so Control::remove and the reloader resolve an alert while the monitor task still runs'
status: Done
assignee: []
created_date: '2026-12-12 17:27'
updated_date: '2026-12-12 23:38'
labels:
  - code-review-rust
  - idioms
dependencies: []
parent_task_id: 'TASK-0365'
modified_files:
  - src/control.rs
  - src/scheduler.rs
  - src/app.rs
priority: medium
ordinal: 1000
dedup_key: 'CONC-8:src/control.rs:Handle::control'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/control.rs:11` (`Handle::control`), `src/control.rs:86` (`Control::remove`), `src/scheduler.rs:192` (`Handle::send`), `src/app.rs:288` (`Reloader::reload`)

**What**: `Handle::control` resolves as soon as `mpsc::Sender::send` has put the command in the 64-slot queue (`src/scheduler.rs:192-194`); nothing tells the caller that the supervisor has applied it. Two callers rely on the command having been applied:

- `Control::remove` (`src/control.rs:86-94`) is documented as "Stops the monitor, then resolves its open alert and waits until that is stored", and the web's delete handler relies on it ("Stopped first, so no beat of a running task lands after the delete", `crates/web/src/manage.rs:358`). In fact the alert is resolved, and the monitor row deleted, while `Command::Remove` may still be waiting behind other commands or behind a `stop()` that is awaiting another task's in-flight beat.
- `Reloader::reload` (`src/app.rs:291-294`) sends `Command::Pause` for each removed monitor through `scheduler::reload` and then calls `alerts.resolve_removed` at once.

In that window the still-running task can record a beat. A Pending to Down transition published after the resolve reaches the forwarder and fires a new alert: for a deleted monitor a "down" notification goes out and is never followed by a resolve, since the alert rows are deleted with the monitor; for a monitor that left the config the alert stays open, as `Command::Pause` then stops the task without publishing an event to resolve it by. A beat landing after the delete also fails with a "cannot store beat" error.

The only test (`removing_resolves_the_open_alert_before_it_returns`, `src/control.rs:182`) uses a paused monitor, whose task records nothing, so the ordering is never exercised.

**Why it matters**: The ordering both doc comments promise is not provided. The window is narrow (a check has to finish between the send and the supervisor applying the command), but when it is hit an alert is sent that nothing resolves. CONC-8 names `oneshot` as the channel for a request that needs a completion signal; the command channel has none.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Control::remove resolves the alert only after the supervisor has stopped the monitor's task (for example a oneshot acknowledgement carried by the command), and its doc comment matches what it does
- [x] #2 The reloader resolves a removed monitor's alert only after its Command::Pause has been applied
- [x] #3 A test removes a running, non-paused monitor whose check is about to report down and sees no alert fired after remove returns

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.01; parent link cleared at triage so the wave can own it.

Commands now carry a oneshot acknowledgement (Queued/Applied): Handle::send returns Applied, which resolves once the supervisor applied the command. MonitorControl::remove for Handle waits for it, so Control::remove resolves the alert only after the task has stopped (and still resolves when the scheduler has stopped, returning SchedulerStopped). scheduler::reload returns Reloaded; the Reloader awaits reloaded.applied() before resolve_removed. AC #3 substitution: removing_a_running_monitor_returns_only_once_its_task_has_stopped holds a down beat in flight and shows remove does not return before it lands, the Down transition is published before remove returns, and nothing is published after; an alert can only fire from such a transition. The forwarder-lag window that remains is filed separately.

<!-- SECTION:NOTES:END -->
