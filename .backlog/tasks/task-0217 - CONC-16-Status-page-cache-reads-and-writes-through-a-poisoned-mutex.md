---
id: TASK-0217
title: 'CONC-16: Status page cache reads and writes through a poisoned mutex'
status: To Do
assignee: []
created_date: '2026-12-04 23:48'
updated_date: '2026-12-05 10:16'
labels:
  - code-review-rust
  - conc
dependencies: []
parent_task_id: 'TASK-0227'
modified_files:
  - crates/web/src/status.rs
priority: medium
ordinal: 1000
dedup_key: 'CONC-16:crates/web/src/status.rs:EntriesCache'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/status.rs:186 (EntriesCache::fresh), crates/web/src/status.rs:193 (EntriesCache::keep)`

**What**: Both methods of `EntriesCache` take the lock with `self.0.lock().unwrap_or_else(PoisonError::into_inner)`, recovering the guard after another thread panicked while holding it. CONC-16 names this exact form as a finding and rejects the "this lock guards no multi-step invariant" argument. The crate's other std mutex, `auth::limiter::Limiter::lock`, already does the prescribed thing (`.expect("login limiter mutex poisoned")` under an `#[expect(clippy::expect_used, reason = ...)]`).

**Why it matters**: Poison recovery keeps serving a public endpoint from a map whose last critical section did not finish, and nobody rechecks the 'single statement' assumption when a critical section grows. The crate is also inconsistent about it: one lock propagates poison, the other bypasses it.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 `EntriesCache::fresh` and `EntriesCache::keep` propagate poison (`.lock().expect("...")` with a call-site `#[expect(clippy::expect_used, reason = "...")]`, as `Limiter::lock` does) or the cache moves to a primitive without poisoning
- [ ] #2 No `PoisonError::into_inner` remains in crates/web/src
<!-- AC:END -->
