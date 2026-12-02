---
id: TASK-0138
title: 'SEC-7: Metrics bearer token compared with a hand-rolled constant-time loop'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:22'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0161'
modified_files:
  - crates/web/src/metrics.rs
priority: low
ordinal: 1000
dedup_key: 'SEC-7:crates/web/src/metrics.rs:same_token'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/metrics.rs:343-352`

**What**: `same_token` folds `a ^ b` over the bytes and wraps the result in `std::hint::black_box`. `black_box` is documented as best-effort and not a guarantee against optimisation, and the fold is not protected from being turned into an early-exit comparison. SEC-7 asks for `subtle::ConstantTimeEq` for this.

**Why it matters**: The configured metrics token is a long-lived shared secret on an endpoint that is public by design; the comparison should rest on a primitive written for the purpose. (The length check still returns early; comparing digests of both sides would remove that too.)
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `same_token` uses `subtle::ConstantTimeEq` (or compares fixed-length SHA-256 digests with it), and `std::hint::black_box` is gone
- [x] #2 The existing metrics-token tests still pass

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.06; parent link cleared at triage so the finding can join a wave.

same_token compares SHA-256 digests of both sides with subtle::ConstantTimeEq (no length early-exit, no black_box). subtle 2.6.1 was already in Cargo.lock transitively; it is now a direct workspace dependency. The metrics tests pass.

<!-- SECTION:NOTES:END -->
