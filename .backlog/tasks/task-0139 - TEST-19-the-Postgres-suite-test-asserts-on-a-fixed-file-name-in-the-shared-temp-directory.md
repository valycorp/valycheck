---
id: TASK-0139
title: 'TEST-19: the Postgres suite test asserts on a fixed file name in the shared temp directory'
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
priority: low
ordinal: 1000
dedup_key: 'TEST-19:crates/store/src/lib.rs:the_store_suite_passes_on_postgres'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/lib.rs:194-198`

**What**: The test builds `std::env::temp_dir().join("valycheck-postgres-backup.db")` and ends with `assert!(!dest.exists())` to show that a refused Postgres backup wrote nothing. The path is the same for every run, user and checkout on the machine.

**Why it matters**: A file of that name left by anything else makes the assertion fail for a reason unrelated to the code, and two runs on one host share it. Every other filesystem test in the crate uses `tempfile::tempdir()`.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `dest` is a path inside a `tempfile::tempdir()` owned by the test

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.05; parent link cleared at triage so the finding can join a wave.
<!-- SECTION:NOTES:END -->
