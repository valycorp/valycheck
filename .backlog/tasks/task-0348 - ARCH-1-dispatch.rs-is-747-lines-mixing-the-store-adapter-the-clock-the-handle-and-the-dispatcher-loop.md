---
id: TASK-0348
title: 'ARCH-1: dispatch.rs is 747 lines mixing the store adapter, the clock, the handle and the dispatcher loop'
status: Done
assignee: []
created_date: '2026-12-12 17:28'
updated_date: '2026-12-12 23:30'
labels:
  - code-review-rust
  - architecture
dependencies: []
parent_task_id: 'TASK-0362'
modified_files:
  - crates/notify/src/dispatch.rs
priority: low
ordinal: 1000
dedup_key: 'ARCH-1:crates/notify/src/dispatch.rs:module'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/dispatch.rs:1`

**What**: The module is 747 lines of production code (its tests already live in `dispatch/tests.rs`), over ARCH-1's 500-line flag, and holds four separable concerns: the `AlertStore` trait with its `valycheck_store::Store` adapter and row conversions (lines 80-213), `Clock` and `deadline` (216-260), `DispatchHandle`/`Input`/`Stopped` (264-346), and `Dispatcher` itself with restore, regroup, flush and send (349-737).

**Why it matters**: The dispatcher's state machine is the hardest code in the crate to review, and it is read past 260 lines of storage mapping and clock code that change for unrelated reasons. `dispatch/` already exists as a directory, so the split costs little.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The `AlertStore` trait with its `Store` impl, and `Clock`, each live in their own module under `dispatch/` (or beside it), re-exported so the public paths in lib.rs do not change
- [x] #2 dispatch.rs is under 500 lines of production code
- [x] #3 No behaviour change: the existing dispatch tests pass unmodified

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.04; parent link cleared at triage so the wave can own it.

Split into dispatch/store.rs (AlertStore + Store impl + row conversions), dispatch/clock.rs (Clock, deadline), dispatch/handle.rs (DispatchHandle, Input, Stopped), re-exported from dispatch so lib.rs paths are unchanged. dispatch.rs is 493 lines of production code. Existing tests pass unmodified (only a new test was appended for TASK-0344).

<!-- SECTION:NOTES:END -->
