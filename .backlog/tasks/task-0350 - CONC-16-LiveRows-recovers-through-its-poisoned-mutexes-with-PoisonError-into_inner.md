---
id: TASK-0350
title: 'CONC-16: LiveRows recovers through its poisoned mutexes with PoisonError::into_inner'
status: To Do
assignee: []
created_date: '2026-12-12 17:31'
updated_date: '2026-12-12 17:47'
labels:
  - code-review-rust
  - concurrency
dependencies: []
parent_task_id: 'TASK-0364'
modified_files:
  - crates/web/src/sse.rs
priority: medium
ordinal: 1000
dedup_key: 'CONC-16:crates/web/src/sse.rs:LiveRows'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/sse.rs:91` (`LiveRows::slot`), `crates/web/src/sse.rs:125` (`LiveRows::snapshot`)

**What**: Both locks of `LiveRows` are taken with `.lock().unwrap_or_else(PoisonError::into_inner)`: the `beats` queue in `slot` and the `snapshot` handle in `snapshot`. Each carries a comment that a panic cannot leave the value half-changed ("every change is one push or pop", "it is one store").

**Why it matters**: CONC-16 names exactly this form as a finding and rejects the "guards no multi-step invariant" argument: it is a claim about today's critical sections that nobody rechecks when one grows. `slot` already does a find, a conditional `pop_front` and a `push_back` under one guard. The other two std mutexes in this crate (`auth::Limiter::lock`, `status::EntriesCache::slot`) propagate poison with `expect`, so the crate is inconsistent; earlier CONC-16 findings (TASK-0125, TASK-0217) were fixed that way.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 LiveRows::slot and LiveRows::snapshot propagate a poisoned lock (expect with a reason, as Limiter::lock does) instead of PoisonError::into_inner
- [ ] #2 No PoisonError::into_inner, get_ref, get_mut or clear_poison remains in crates/web/src
- [ ] #3 The two 'a panic cannot leave ... half-changed' comments are removed or replaced by the expect reason
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.06; parent link cleared at triage so the wave can own it.
<!-- SECTION:NOTES:END -->
