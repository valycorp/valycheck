---
id: TASK-0115
title: 'SEC-25: Store::backup checks dest with try_exists then renames over it, so a file created in between is overwritten'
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
  - crates/store/src/backup.rs
priority: medium
ordinal: 1000
dedup_key: 'SEC-25:crates/store/src/backup.rs:Store::backup'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/backup.rs:36`, `crates/store/src/backup.rs:43`, `crates/store/src/backup.rs:52`

**What**: `backup` promises that `dest` "must not exist yet" and the test `a_backup_never_overwrites_a_file` pins that. The guarantee rests on `dest.try_exists()` at line 36, but the file is put in place much later by `std::fs::rename(&partial, dest)` at line 52, after the whole `VACUUM INTO` has run. `rename` replaces an existing destination, so anything created at `dest` during the copy (a second `valycheck backup` to the same path, another tool) is silently overwritten. The `.partial` name is also shared: line 43 deletes whatever is there, so two concurrent backups to the same `dest` delete each other's in-progress copy.

**Why it matters**: The no-overwrite contract is check-then-act across a window as long as the copy takes; on a large database that is seconds to minutes. The loser of the race loses a backup file with no error.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The final step fails with `AlreadyExists` when `dest` appeared after the initial check (for example `hard_link(partial, dest)` then remove the partial, or a no-replace rename), instead of replacing it
- [x] #2 Two concurrent backups to the same `dest` cannot delete or clobber each other's partial file (unique partial name or an exclusive create)
- [x] #3 A test creates `dest` after the backup starts (or pre-creates it between check and rename via a seam) and asserts the existing file is kept

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.05; parent link cleared at triage so the finding can join a wave.

The copy goes to a unique `<dest>.<pid>-<n>.partial` reserved with create_new, and is put in place with hard_link (fails AlreadyExists, never replaces) then the partial is removed. Tests: a_file_that_appears_at_dest_during_the_copy_is_kept (seam: put_in_place), concurrent_backups_to_one_dest_leave_one_intact_copy, reserved_partials_never_collide. The binary rotate() now also recognises tagged partials. Backups now need a file system with hard links (README notes it).

<!-- SECTION:NOTES:END -->
