---
id: TASK-0149
title: 'API-13: TEST_GROUP_KEY from valycheck-notify is re-exported under a second public path'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:32'
labels:
  - code-review-rust
  - structure
dependencies: []
parent_task_id: 'TASK-0162'
modified_files:
  - crates/web/src/alerts.rs
  - crates/web/src/lib.rs
priority: low
ordinal: 1000
dedup_key: 'API-13:crates/web/src/alerts.rs:TEST_GROUP_KEY'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/alerts.rs:44` (`pub use valycheck_notify::TEST_GROUP_KEY;`), `crates/web/src/lib.rs:42`

**What**: The constant belongs to `valycheck-notify`, which the binary depends on directly; the web crate re-exports it as `valycheck_web::TEST_GROUP_KEY`, giving the same item two public names. API-13: foreign items come from their own crate.

**Why it matters**: Readers cannot tell whether the two paths are the same constant, and the web crate's API grows an item it does not own.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `alerts.rs` imports the constant privately (`use valycheck_notify::TEST_GROUP_KEY;`) and `lib.rs` no longer re-exports it
- [x] #2 Any outside user names it as `valycheck_notify::TEST_GROUP_KEY`

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.06; parent link cleared at triage so the finding can join a wave.
<!-- SECTION:NOTES:END -->
