---
id: TASK-0330
title: 'API-2: Interval::from_secs builds a zero Interval; the "must not be zero" rule is a comment only'
status: Done
assignee: []
created_date: '2026-12-12 17:26'
updated_date: '2026-12-12 23:33'
labels:
  - code-review-rust
  - api
dependencies: []
parent_task_id: 'TASK-0360'
modified_files:
  - crates/core/src/interval.rs
priority: low
ordinal: 1000
dedup_key: 'API-2:crates/core/src/interval.rs:Interval::from_secs'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/core/src/interval.rs:31-34`

**What**: `Interval` documents itself as a positive, printable duration, and `Interval::new` and `FromStr` enforce that. The third constructor, `pub(crate) const fn from_secs(secs: u64)`, carries the rule as a doc line (`secs must not be zero`) and enforces nothing: `from_secs(0)` is a zero `Interval`, and `from_secs(u64::MAX)` is one that `Interval::new` would refuse as unprintable (it takes the `Err` arm of `Display` at line 64). It backs the public constants `DEFAULT_TIMEOUT` (`check.rs:106`) and `MIN_INTERVAL` (`monitor.rs:168`).

**Why it matters**: Every consumer relies on `Interval` never being zero (a zero monitor interval is a busy loop, a zero timeout fails every check). The function is already `const`, so an `assert!` in it, or a `NonZero<u64>` parameter, would turn a wrong literal into a compile error at the constant's definition at no runtime cost, which is what API-2 asks of a panicking constructor offered for literals.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Interval::from_secs cannot yield a zero or unprintable Interval: a wrong literal in a const fails to compile (const assert or a NonZero parameter)
- [x] #2 DEFAULT_TIMEOUT and MIN_INTERVAL still build as consts, and the doc line states what is enforced

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.03; parent link cleared at triage so the wave can own it.

Interval::from_secs now asserts 1 <= secs <= i64::MAX in its const body, so a wrong literal in DEFAULT_TIMEOUT or MIN_INTERVAL fails const evaluation at compile time; doc states the rule under # Panics. Test from_secs_keeps_the_interval_rules.

<!-- SECTION:NOTES:END -->
