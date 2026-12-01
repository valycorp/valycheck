---
id: TASK-0120
title: 'SEC-33: Unauthenticated login and setup run argon2 with no concurrency bound'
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
  - crates/web/src/auth.rs
priority: medium
ordinal: 1000
dedup_key: 'SEC-33:crates/web/src/auth.rs:verify_password'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/auth.rs:308-318` (`verify_password`), `crates/web/src/auth.rs:421` (`setup` hashing)

**What**: `POST /login` hands every request to `tokio::task::spawn_blocking` for an argon2id verification at the crate defaults (about 19 MiB each) with nothing capping how many run at once; `POST /setup` does the same with `hash_password` while no admin exists. The password length is capped (`MAX_PASSWORD_BYTES`) but the number of simultaneous hashes is not, and the per-address limiter only counts failures after they finish.

**Why it matters**: A burst of unauthenticated requests fills tokio's blocking pool (512 threads by default) with argon2 jobs: roughly 10 GiB of memory and every core pinned, which also starves the scheduler's own blocking work in the same process. This is a remote resource-exhaustion path on a public endpoint.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Password hashing and verification go through a bounded gate (for example a `tokio::sync::Semaphore` with a small named-constant permit count), and requests beyond it wait or get `429`/`503`
- [x] #2 A test shows that more concurrent logins than the bound never run more than the bound of argon2 jobs at once

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.06; parent link cleared at triage so the finding can join a wave.

argon2 verify (login) and hash (setup) go through a process-wide HashGate (tokio Semaphore, MAX_CONCURRENT_HASHES = 2); excess requests wait. The permit moves into the blocking job, so a dropped request cannot exceed the bound. AC #2 substitution: the test (argon2_jobs_never_run_past_the_gate_bound) drives the gate directly with 4x the bound of overlapping jobs and asserts at most the bound run at once, since a login-level test cannot observe argon2 concurrency without instrumenting production code.

<!-- SECTION:NOTES:END -->
