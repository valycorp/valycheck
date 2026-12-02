---
id: TASK-0172
title: 'TEST-29: store database.rs tests still use assert!(matches!(..)) instead of std assert_matches!'
status: Done
assignee: []
created_date: '2026-12-01 22:41'
updated_date: '2026-12-02 20:04'
labels:
  - code-review-rust
  - test-quality
dependencies: []
parent_task_id: 'TASK-0174'
modified_files:
  - crates/store/src/database.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/database.rs:168`, `:172`, `:187`, `:191`, `:195`

**What**: The `PostgresUrl` / `ssl_mode` tests still hand-roll `assert!(matches!(value, Pattern))`. TEST-29 (TASK-0137) converted the rest of the store crate's tests to `std::assert_matches!`; this file was not in that task's list. The negated form at `:200` (`assert!(!matches!(..))`) has no `assert_matches!` equivalent and can stay.

**Why it matters**: On failure these report only the stringified expression (two add `{err:?}` by hand), not the value actually returned.

**Origin**: discovered during TASK-0160 while fixing TASK-0137.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The positive pattern assertions in database.rs tests use assert_matches! (imported with use std::assert_matches;)

<!-- AC:END -->
