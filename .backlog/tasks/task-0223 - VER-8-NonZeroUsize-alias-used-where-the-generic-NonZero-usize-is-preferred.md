---
id: TASK-0223
title: 'VER-8: NonZeroUsize alias used where the generic NonZero<usize> is preferred'
status: Done
assignee: []
created_date: '2026-12-04 23:48'
updated_date: '2026-12-05 10:30'
labels:
  - code-review-rust
  - ver
dependencies: []
parent_task_id: 'TASK-0229'
modified_files:
  - src/backup.rs
priority: low
ordinal: 1000
dedup_key: 'VER-8:src/backup.rs:BackupSettings'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/backup.rs:14, src/backup.rs:51, src/backup.rs:147, src/backup.rs:167, src/backup.rs:195, src/backup.rs:239`

**What**: The backup rotation count is typed `std::num::NonZeroUsize` in `BackupSettings::backup_keep` and in the signatures of `scheduled`, `run_once`, `rotate` and `expired`. The workspace `rust-version` is 1.100.0, well past 1.79 where the unified `NonZero<T>` generic was stabilised.

**Why it matters**: Style only: VER-8 prefers `NonZero<usize>` in new code so one generic spelling is used across the codebase. No behaviour changes.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `src/backup.rs` spells the type `NonZero<usize>` (import `std::num::NonZero`) in `BackupSettings` and the functions that take the count, test helper included
- [x] #2 clap still parses `--backup-keep` / `VALYCHECK_BACKUP_KEEP` and rejects `0`

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
src/backup.rs uses NonZero<usize>; added the_backup_count_is_parsed_and_zero_is_refused for AC2.
<!-- SECTION:NOTES:END -->
