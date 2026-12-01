---
id: TASK-0125
title: 'CONC-16: Limiter recovers a poisoned mutex with PoisonError::into_inner'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:22'
labels:
  - code-review-rust
  - idioms
dependencies: []
parent_task_id: 'TASK-0161'
modified_files:
  - crates/web/src/auth/limiter.rs
priority: medium
ordinal: 1000
dedup_key: 'CONC-16:crates/web/src/auth/limiter.rs:Limiter::lock'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/auth/limiter.rs:77-81`

**What**: `Limiter::lock` is `self.windows.lock().unwrap_or_else(PoisonError::into_inner)`, with the comment "every update leaves it consistent". CONC-16 names exactly this form as a finding and rejects that justification: it is a claim about today's critical sections (`fail` already does retain, entry, reset and increment under one guard).

**Why it matters**: The map decides whether a login attempt is allowed. Reading through a poisoned lock means security decisions are made on state a panicking thread may have left half-updated.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The lock is taken with `.lock().expect("login limiter mutex poisoned")` (or the map moves to a primitive without poisoning), and the "even if a thread panicked" comment is gone
- [x] #2 `cargo clippy` stays clean under the workspace `expect_used` policy (a reasoned `#[expect]` at the call site if needed)

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.06; parent link cleared at triage so the finding can join a wave.

Limiter::lock uses .lock().expect("login limiter mutex poisoned") with #[expect(clippy::expect_used, reason)]; the old comment is gone. ops verify (clippy -D warnings) is clean.

<!-- SECTION:NOTES:END -->
