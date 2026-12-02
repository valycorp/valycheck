---
id: TASK-0086
title: 'CONC-16: Pushes::lock recovers through a poisoned Mutex with PoisonError::into_inner'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:20'
labels:
  - code-review-rust
  - concurrency
dependencies: []
parent_task_id: 'TASK-0152'
modified_files:
  - src/scheduler.rs
priority: medium
ordinal: 1000
dedup_key: 'CONC-16:src/scheduler.rs:Pushes::lock'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/scheduler.rs:192`

**What**: `Pushes::lock` returns `self.inboxes.lock().unwrap_or_else(PoisonError::into_inner)`, with a comment that every change is a single insert or remove. `PushSink::push` (`src/scheduler.rs:218-229`) runs `inbox.check.accepts(token)`, `try_send` and a `tracing` call for every inbox while holding the guard, so a panic there poisons the map and every later caller silently continues.

**Why it matters**: CONC-16: recovering through a poisoned lock hides the panic that caused it; "this lock guards no multi-step invariant" is a claim about today's critical sections only.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Pushes::lock propagates poisoning (expect with a message) or the map moves to a structure without poisoning
- [x] #2 The push endpoint behaviour is unchanged, covered by the existing push tests

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.01; parent link cleared at triage so the finding can join a wave.

Fixed in wave TASK-0152: Pushes::lock uses expect("push inboxes lock poisoned") under a reasoned allow(clippy::expect_used).

<!-- SECTION:NOTES:END -->
