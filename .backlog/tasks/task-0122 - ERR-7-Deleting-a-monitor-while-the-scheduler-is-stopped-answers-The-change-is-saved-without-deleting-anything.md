---
id: TASK-0122
title: 'ERR-7: Deleting a monitor while the scheduler is stopped answers "The change is saved" without deleting anything'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:32'
labels:
  - code-review-rust
  - idioms
dependencies: []
parent_task_id: 'TASK-0162'
modified_files:
  - crates/web/src/manage.rs
priority: medium
ordinal: 1000
dedup_key: 'ERR-7:crates/web/src/manage.rs:delete'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/manage.rs:323-339` (`delete`), with `crates/web/src/manage.rs:86-90` (`From<SchedulerStopped> for Failure`) and `:70-74` (the message)

**What**: `delete` calls `control.remove(id).await?` before `store.delete_monitor`. When the scheduler has stopped, `?` converts `SchedulerStopped` into `Failure::Stopped`, whose page reads "The change is saved, but the scheduler is not running; it applies when valycheck next starts." In this handler nothing has been saved: the function returned before the store delete, and the monitor will run again on the next start. The blanket `From` conversion is right for `create`, `update` and `set_health` (store first, control second) and wrong for the one caller with the opposite order.

**Why it matters**: The admin is told a delete succeeded when it did not, and the monitor silently comes back. `manage/tests.rs` has no case for any handler with a stopped scheduler, so the difference is untested.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `delete` with a stopped scheduler either deletes the stored monitor (no task is running to race it) or answers with a message that says the monitor was not deleted
- [x] #2 Tests cover create, update, pause/resume and delete against a `MonitorControl` that returns `SchedulerStopped`, asserting both the response and what the store holds

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.06; parent link cleared at triage so the finding can join a wave.

delete now treats SchedulerStopped from control.remove as "no task is running" and deletes the stored monitor (manage.rs). Recorder in manage/tests.rs gained a stopped mode; tests cover create, update, pause, resume (503 + stored) and delete (303 + gone).

<!-- SECTION:NOTES:END -->
