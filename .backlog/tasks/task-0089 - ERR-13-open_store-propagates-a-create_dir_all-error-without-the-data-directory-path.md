---
id: TASK-0089
title: 'ERR-13: open_store propagates a create_dir_all error without the data directory path'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:37'
labels:
  - code-review-rust
  - error-handling
dependencies: []
parent_task_id: 'TASK-0153'
modified_files:
  - src/app.rs
priority: medium
ordinal: 1000
dedup_key: 'ERR-13:src/app.rs:open_store'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/app.rs:108`

**What**: `std::fs::create_dir_all(&settings.data_dir)?` propagates a bare `io::Error` as `Box<dyn Error>`. It reaches the user as `valycheck: Permission denied (os error 13)` (via `main::fail` for `admin set-password`) or as a bare `tracing::error!("{err}")` (`src/main.rs:51`) at startup, with no path and no hint that the data directory is what failed.

**Why it matters**: The default `data_dir` is the relative `data`, so the failing path depends on the working directory; the message gives an operator nothing to act on.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The error names the data directory and the operation ("cannot create data directory <path>: ...")
- [x] #2 A test asserts the path appears in the message

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.01; parent link cleared at triage so the finding can join a wave.

open_store maps the create_dir_all error to "cannot create data directory <path>: <cause>"; test app::tests::a_data_directory_that_cannot_be_created_is_named.

<!-- SECTION:NOTES:END -->
