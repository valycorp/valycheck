---
id: TASK-0129
title: 'DUP-1: enable_totp and replace_recovery_codes repeat the same delete-and-insert block for recovery codes'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:33'
labels:
  - code-review-rust
  - duplication
dependencies: []
parent_task_id: 'TASK-0159'
modified_files:
  - crates/store/src/totp.rs
priority: low
ordinal: 1000
dedup_key: 'DUP-1:crates/store/src/totp.rs:Store::replace_recovery_codes'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/totp.rs:67-73` and `crates/store/src/totp.rs:148-154`

**What**: Both transactions contain the identical seven lines: `DELETE FROM totp_recovery_codes`, then a loop inserting each hash with `INSERT INTO totp_recovery_codes (hash) VALUES ($1)`. The surrounding shape (begin, conditional first statement, rollback and `return Ok(false)` when no row was affected, commit) is the same too.

**Why it matters**: This is security-relevant code where the two copies must stay in step (for example if codes gain a column or the insert becomes a single batched statement). A change applied to one path only leaves enrolment and regeneration storing codes differently.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The recovery-code replacement exists once (a helper compiled per backend, in the style of the other per-backend code in the crate) and both methods call it
- [x] #2 The totp suite passes unchanged on both backends

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.05; parent link cleared at triage so the finding can join a wave.

then_replace_recovery_codes! (compiled per backend inside with_pool!) holds the transaction, conditional first statement, delete-and-insert and commit/rollback; enable_totp and replace_recovery_codes both use it. Totp suite passed on SQLite (ops test) and Postgres (ignored suite run locally).

<!-- SECTION:NOTES:END -->
