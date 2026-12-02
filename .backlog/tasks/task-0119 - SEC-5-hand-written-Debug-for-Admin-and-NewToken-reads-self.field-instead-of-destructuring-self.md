---
id: TASK-0119
title: 'SEC-5: hand-written Debug for Admin and NewToken reads self.field instead of destructuring self'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:33'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0159'
modified_files:
  - crates/store/src/admin.rs
  - crates/store/src/tokens.rs
priority: low
ordinal: 1000
dedup_key: 'SEC-5:crates/store/src/admin.rs:Admin'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/admin.rs:16-23` (`impl fmt::Debug for Admin`), `crates/store/src/tokens.rs:79-88` (`impl fmt::Debug for NewToken`)

**What**: Both impls redact the hash correctly but list the other fields by hand through `self.username`, `self.name`, `self.scopes`, `self.created_at`. Nothing ties the impl to the struct definition.

**Why it matters**: SEC-5: a field added to either struct compiles without touching `Debug`, so it is either dropped from the output for good or, when it is a new secret and someone adds it by pattern, leaked. `let Admin { username, password_hash: _ } = self;` makes the compiler force that decision.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `Debug for Admin` and `Debug for NewToken` destructure `self` exhaustively (no `..`), ignoring the hash with `_`
- [x] #2 The `debug_hides_the_hash` tests in both modules still pass

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.05; parent link cleared at triage so the finding can join a wave.

Both Debug impls destructure self exhaustively with hash fields as _.

<!-- SECTION:NOTES:END -->
