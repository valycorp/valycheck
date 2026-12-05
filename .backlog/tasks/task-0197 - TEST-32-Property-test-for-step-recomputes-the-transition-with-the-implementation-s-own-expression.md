---
id: TASK-0197
title: 'TEST-32: Property test for step() recomputes the transition with the implementation''s own expression'
status: To Do
assignee: []
created_date: '2026-12-04 23:48'
updated_date: '2026-12-05 10:16'
labels:
  - code-review-rust
  - test
dependencies: []
parent_task_id: 'TASK-0224'
modified_files:
  - crates/core/src/step.rs
priority: low
ordinal: 1000
dedup_key: 'TEST-32:crates/core/src/step.rs:transition_only_on_a_change_of_kind'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/core/src/step.rs:224-229`

**What**: The proptest computes `changed = discriminant(&prev) != discriminant(&next)` and asserts `transition == changed.then_some(Transition { from: prev, to: next, at: AT })`, which is line for line the body of `step()` at step.rs:52-53. The follow-up `prop_assert_ne!(t.from, t.to)` is implied by the same expression. The property therefore states that `step` equals its own formula.

**Why it matters**: TEST-32: a test that recomputes the expected value with the implementation's logic verifies that the code equals itself. It reads as coverage of the documented contract on `Transition` (a transition exactly when the health moves between Up, Pending and Down; never out of Maintenance or Paused; a raised pending attempt is not one) without stating any of it independently, so a wrong notion of 'kind' would be wrong in both places and still pass.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 The property is stated without `discriminant` or any expression copied from `step`: for example, a transition is emitted exactly when the pair (prev, next) is one of the enumerated kind changes among Up, Pending and Down, `from == prev`, `to == next`, `at` is the given time, and Pending{n} to Pending{m} emits none
- [ ] #2 The rewritten property fails if `step` is changed to compare with `!=` on the whole `Health` value (so a pending attempt bump would count as a transition)
<!-- AC:END -->
