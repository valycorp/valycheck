---
id: TASK-0141
title: 'TEST-6: the concurrency guarantees documented for TOTP acceptance, enrolment and the rollup jobs have no test'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:41'
labels:
  - code-review-rust
  - test-quality
dependencies: []
parent_task_id: 'TASK-0160'
modified_files:
  - crates/store/src/totp.rs
  - crates/store/src/rollup.rs
priority: low
ordinal: 1000
dedup_key: 'TEST-6:crates/store/src/totp.rs:Store::accept_totp_step'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/totp.rs:79-97` (`accept_totp_step`), `crates/store/src/totp.rs:42-77` (`enable_totp`), `crates/store/src/totp.rs:124-158` (`replace_recovery_codes`), `crates/store/src/rollup.rs:417-421` and `:438-443` (`begin_exclusive`)

**What**: The docs state specific race outcomes: "two requests racing with one code cannot both pass", "two racing enrolments cannot replace each other's key and codes", a racing disable "waits for this transaction or makes it find no key", and `begin_exclusive` exists so rollup and prune runs "run one at a time". Every test in the suite drives these methods sequentially from one task; none issues two calls concurrently on either backend.

**Why it matters**: These are the properties that stop TOTP code replay and double-counted rollups, and they depend on per-backend behaviour (SQLite's single writer, Postgres re-checking the `WHERE`, the advisory lock). A refactor that splits the conditional update into read-then-write, or drops the lock, passes the whole suite.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A suite case fires N concurrent `accept_totp_step` calls for one step and asserts exactly one returns true, on both backends
- [x] #2 A suite case runs concurrent `enable_totp` calls with different keys and asserts one wins and the stored recovery codes belong to the stored key
- [x] #3 A suite case runs `roll_up` (and `prune`) concurrently and asserts the result equals a single run

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.05; parent link cleared at triage so the finding can join a wave.
<!-- SECTION:NOTES:END -->
