---
id: TASK-0355
title: 'CL-3: deleting a monitor stops its task before the store delete, and a failed delete leaves it stored but not running'
status: Done
assignee: []
created_date: '2026-12-12 17:31'
updated_date: '2026-12-12 23:38'
labels:
  - code-review-rust
  - cognitive-load
dependencies: []
parent_task_id: 'TASK-0365'
modified_files:
  - crates/web/src/manage.rs
priority: low
ordinal: 1000
dedup_key: 'CL-3:crates/web/src/manage.rs:delete'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/manage.rs:348` (`delete`, the order at `:361`-`:366`)

**What**: `delete` calls `control.remove(id)` first, "so no beat of a running task lands after the delete", then `store.delete_monitor`. When the store delete fails, the handler answers the 500 page and returns. The monitor is still stored and still listed with its last health, but its task has been stopped and nothing starts it again until valycheck restarts or the monitor is edited (`update` calls `control.restart`).

**Why it matters**: The handler assumes the second step succeeds once the first has. For an uptime monitor the failure mode is the quiet one: a monitor that looks present, shows its last "up", and runs no checks. The admin sees "Something went wrong on our side" and has no sign that monitoring stopped. Every other handler here stores first and tells the scheduler second, so a failure leaves the scheduler running what is stored.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 When store.delete_monitor fails after control.remove succeeded, the monitor's task is started again from what is stored (control.restart), or the delete is ordered so no such window exists
- [x] #2 A test with a failing store delete shows the monitor still runs (the control saw a restart) and the 500 page is answered

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.06; parent link cleared at triage so the wave can own it.

delete now restarts the monitor (control.restart) when store.delete_monitor fails after control.remove succeeded, then answers the 500. Test: a_delete_the_store_refuses_starts_the_stopped_monitor_again (the recording control closes the store on remove; calls are [Remove, Restart], status 500).

<!-- SECTION:NOTES:END -->
