---
id: TASK-0137
title: 'TEST-29: store tests use assert!(matches!(..)) where std assert_matches! reports the actual value'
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
  - crates/store/src/lib.rs
  - crates/store/src/beats.rs
  - crates/store/src/monitors.rs
  - crates/store/src/codec.rs
  - crates/store/src/backup.rs
  - crates/store/src/rollup.rs
priority: low
ordinal: 1000
dedup_key: 'TEST-29:crates/store/src/monitors.rs:tests'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/lib.rs:196`, `crates/store/src/beats.rs:198`, `crates/store/src/monitors.rs:272`, `:293`, `:298`, `:302`, `crates/store/src/codec.rs:132`, `crates/store/src/backup.rs:168-171`, `crates/store/src/rollup.rs:788`

**What**: Nine assertions hand-roll `assert!(matches!(value, Pattern))`. Only two of them add the value to the failure message by hand (`lib.rs:196`, `backup.rs:170`); the rest fail with just the stringified expression. The workspace `rust-version` is 1.100.0, past the 1.96 stabilisation of `std::assert_matches!`.

**Why it matters**: When one of these fails on the Postgres run in CI, the output does not say which error was actually returned, and that run needs Docker to reproduce.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The listed assertions use `assert_matches!` (imported with `use std::assert_matches;`), including the guard forms
- [x] #2 No third-party `assert_matches` crate is added

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.05; parent link cleared at triage so the finding can join a wave.
<!-- SECTION:NOTES:END -->
