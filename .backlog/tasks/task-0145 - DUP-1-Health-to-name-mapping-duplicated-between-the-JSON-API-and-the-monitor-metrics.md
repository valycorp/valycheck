---
id: TASK-0145
title: 'DUP-1: Health-to-name mapping duplicated between the JSON API and the monitor metrics'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:32'
labels:
  - code-review-rust
  - duplication
dependencies: []
parent_task_id: 'TASK-0162'
modified_files:
  - crates/web/src/api.rs
  - crates/web/src/metrics.rs
priority: low
ordinal: 1000
dedup_key: 'DUP-1:crates/web/src/api.rs:health_name'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/api.rs:190-198` (`health_name`), `crates/web/src/metrics.rs:400-408` (`state_name`), plus the parallel list `STATES` at `crates/web/src/metrics.rs:398`

**What**: Two identical nine-line `const fn`s map `Health` to `up`/`pending`/`down`/`maintenance`/`paused`, and `STATES` repeats the five names a third time by hand.

**Why it matters**: A new `Health` variant forces both matches to change (the compiler catches that) but not `STATES`, so `valycheck_monitor_health` would silently lack the new state's series.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 One function maps `Health` to its public name and both modules use it
- [x] #2 `STATES` is derived from, or checked by a test against, the same mapping

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.06; parent link cleared at triage so the finding can join a wave.
<!-- SECTION:NOTES:END -->
