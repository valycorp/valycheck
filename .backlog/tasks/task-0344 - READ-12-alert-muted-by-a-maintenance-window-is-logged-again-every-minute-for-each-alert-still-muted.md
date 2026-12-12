---
id: TASK-0344
title: 'READ-12: "alert muted by a maintenance window" is logged again every minute for each alert still muted'
status: To Do
assignee: []
created_date: '2026-12-12 17:28'
updated_date: '2026-12-12 17:47'
labels:
  - code-review-rust
  - readability
dependencies: []
parent_task_id: 'TASK-0362'
modified_files:
  - crates/notify/src/dispatch.rs
priority: low
ordinal: 1000
dedup_key: 'READ-12:crates/notify/src/dispatch.rs:Dispatcher::group'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/dispatch.rs:447` (in `Dispatcher::group`, reached from `Dispatcher::unmute` at `crates/notify/src/dispatch.rs:464`)

**What**: `group` emits `tracing::info!(%fingerprint, window, "alert muted by a maintenance window")` whenever a firing alert is covered by a window. `unmute` runs every `MUTE_RECHECK` (1 minute) and calls `group` for every open alert in `self.muted`; each one still covered takes the same branch and logs the same info event again. One event therefore stands for two different facts: an alert that has just been muted, and an alert that is still muted at a recheck.

**Why it matters**: A two-hour window over 50 down monitors writes about 6,000 identical info lines, and nothing in the event distinguishes the first (the one an operator wants) from the repeats. READ-12 asks for events that can be grouped and queried by a stable identity; the nearest rule, as no rule covers log volume directly.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 An alert muted by a window logs the info event once, when it enters `muted`, not at every recheck while it stays muted
- [ ] #2 A test or log assertion covers a muted alert staying muted across at least two rechecks
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.04; parent link cleared at triage so the wave can own it.
<!-- SECTION:NOTES:END -->
