---
id: TASK-0347
title: 'READ-5: Recurrence::new keeps weekdays as given while the config path sorts and dedups them'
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
  - crates/notify/src/maintenance.rs
priority: low
ordinal: 1000
dedup_key: 'READ-5:crates/notify/src/maintenance.rs:Recurrence::new'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/maintenance.rs:229` (`Recurrence::new`), `crates/notify/src/maintenance.rs:379` (`TryFrom<RecurringDef> for Recurrence`)

**What**: The deserialization path removes repeated weekdays and sorts them Monday first before calling `Recurrence::new`; the public constructor itself stores `weekdays` exactly as passed. `Recurrence` derives `PartialEq`/`Eq` and its `Display` joins the stored list, so `Recurrence::new(at, len, tz, vec![Sunday, Monday, Monday])` is unequal to the same schedule read from TOML and prints `sun, mon, mon`. The "sorted, no repeats" invariant lives in one caller rather than in the type.

**Why it matters**: Dormant today (the only caller is the `TryFrom` impl), but `Recurrence::new` is exported, and the first direct caller, such as recurring windows from the web UI, gets values that compare and print differently from configured ones. READ-5: make the invariant explicit where the value is built.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 `Recurrence::new` normalizes `weekdays` (sorted Monday first, no repeats), and `TryFrom<RecurringDef>` relies on it
- [ ] #2 A test shows two recurrences built from the same days in different order, with repeats, are equal and display the same
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.04; parent link cleared at triage so the wave can own it.
<!-- SECTION:NOTES:END -->
