---
id: TASK-0091
title: 'ERR-13: Scheduled backup and rotation errors omit the path that failed'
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
  - src/backup.rs
priority: low
ordinal: 1000
dedup_key: 'ERR-13:src/backup.rs:rotate'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/backup.rs:99`, `src/backup.rs:179`, `src/backup.rs:191`, `src/backup.rs:192`, `src/backup.rs:202`

**What**: `rotate` uses `?` on `std::fs::read_dir(dir)`, on each directory entry and on `std::fs::remove_file(dir.join(name))`; `backup_into` on `std::fs::create_dir_all(dir)`; `once` on `db.try_exists()`. The errors are logged as `rotating backups failed: {e}` / `scheduled backup failed: {e}` (`src/backup.rs:166`, `src/backup.rs:173`) or printed by `main::fail`, none with the file or directory involved.

**Why it matters**: "rotating backups failed: Permission denied (os error 13)" does not say which backup file could not be deleted; the job retries every interval and logs the same unusable line.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Every std::fs error in backup.rs carries the path it concerns
- [x] #2 rotate reports which file it could not delete

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.01; parent link cleared at triage so the finding can join a wave.

Every std/tokio fs call in backup.rs (try_exists, create_dir_all, read_dir, next_entry, remove_file) now names its path; rotate returns Result<usize, String> and names the file it could not delete. Test rotation_names_the_directory_it_cannot_read.

<!-- SECTION:NOTES:END -->
