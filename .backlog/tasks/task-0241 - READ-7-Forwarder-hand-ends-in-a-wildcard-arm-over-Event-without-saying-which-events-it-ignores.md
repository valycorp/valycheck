---
id: TASK-0241
title: 'READ-7: Forwarder::hand ends in a wildcard arm over Event without saying which events it ignores'
status: Done
assignee: []
created_date: '2026-12-05 20:07'
updated_date: '2026-12-06 08:22'
labels:
  - code-review-rust
  - readability
dependencies: []
parent_task_id: 'TASK-0296'
modified_files:
  - src/app/alerting.rs
priority: low
ordinal: 1000
dedup_key: 'READ-7:src/app/alerting.rs:Forwarder::hand'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/app/alerting.rs:386-390` (`Forwarder::hand`)

**What**: `hand` matches `Event::Transition { .. }`, then `Event::State { health: Health::Paused | Health::Maintenance }`, then `_ => Ok(())`. `Event` (`crates/core/src/event.rs`) is not `#[non_exhaustive]`, so the wildcard is a choice. It stands for `Event::Beat` and for the `State` events whose health is `Up`, `Pending` or `Down`, and it says so nowhere.

**Why it matters**: This match decides which scheduler events reach alerting. A variant added to `Event` later, or a health state that should resolve or fire an alert, is silently ignored here, where the compiler would flag it if the arms were written out. Same shape as TASK-0095 and TASK-0106.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `hand` matches the ignored shapes by name (`Event::Beat`, and the `State` events for the other healths), or keeps a wildcard with a comment that names what it ignores

<!-- AC:END -->
