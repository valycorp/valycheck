---
id: TASK-0076
title: 'READ-12: Dispatcher log events interpolate errors into the message instead of structured fields'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:16'
labels:
  - code-review-rust
  - read
dependencies: []
parent_task_id: 'TASK-0156'
modified_files:
  - crates/notify/src/dispatch.rs
priority: low
ordinal: 1000
dedup_key: 'READ-12:crates/notify/src/dispatch.rs:Dispatcher'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/dispatch.rs`
- `:417` `tracing::error!("cannot restore the notification log: {e}")`
- `:420` `tracing::error!("cannot restore open alerts: {e}")`
- `:435` `tracing::error!("cannot restore resolved alerts: {e}")`
- `:486` `tracing::error!(monitor = %monitor, "cannot store alert: {e}")`
- `:524` `tracing::error!(group = %send.group_key, "cannot log notification: {e}")`
- `:527` `tracing::warn!(receiver = %send.receiver, group = %send.group_key, "send failed: {error}")`

**What**: The error is baked into the message text. Three of the six events carry no fields at all; the others mix named fields with an interpolated error.

**Why it matters**: READ-12. These are the events an operator alerts on (store unavailable, receiver failing). With the error in the message nothing downstream can group "send failed" by receiver independently of error text, or filter on the error.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Each event has a constant message and records the error as a named field (e.g. `error = %e`)
- [x] #2 Field names are consistent across the six events (`receiver`, `group`, `monitor`, `error`)

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.04; parent link cleared at triage so the finding can join a wave.

Fixed in wave TASK-0156: all six events use constant messages with error = %e; receiver/group/monitor field names consistent (cannot log notification now also carries receiver).

<!-- SECTION:NOTES:END -->
