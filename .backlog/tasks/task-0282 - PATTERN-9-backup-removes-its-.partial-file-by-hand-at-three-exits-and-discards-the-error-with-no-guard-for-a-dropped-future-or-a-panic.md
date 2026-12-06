---
id: TASK-0282
title: 'PATTERN-9: backup removes its .partial file by hand at three exits and discards the error, with no guard for a dropped future or a panic'
status: Done
assignee: []
created_date: '2026-12-05 20:17'
updated_date: '2026-12-06 08:52'
labels:
  - code-review-rust
  - patterns
dependencies: []
parent_task_id: 'TASK-0306'
modified_files:
  - crates/store/src/backup.rs
priority: low
ordinal: 1000
dedup_key: 'PATTERN-9:crates/store/src/backup.rs:Store::backup'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/backup.rs:54`, `:58` and `:91` (`let _ = fs::remove_file(&partial).await`), in `Store::backup` and `put_in_place`

**What**: the reserved `.partial` file is cleaned up by a separate call at each of the three exits (the name is not UTF-8, `VACUUM INTO` failed, the link succeeded or failed), each discarding the result. There is no value whose `Drop` owns the file, so the two remaining exits, a panic between `reserve_partial` and `put_in_place` and the future being dropped (a shutdown or a timeout while the copy runs), leave the file behind. When a removal fails the operator is told nothing: the error that was being reported is returned, and a full copy of the database stays next to `dest` with no log line.

**Why it matters**: the doc says a `.partial` left by an interrupted run is left alone, which is right for a file found at the start of a later run; it should not also describe what happens when this run's own cleanup fails. The removal is a local unlink, so a guard can do it synchronously in `Drop` (`std::fs::remove_file`), which covers every exit including unwinding and cancellation. The scheduled backups rotate stale `.partial` files in the root crate, but `valycheck backup <dest>` once does not.

**Note**: a `Drop` impl must not panic, and a guard cannot log with `tracing` in every runtime; returning the removal error from the success path (or `tracing::warn!` in the non-Drop exits) both work.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 One guard value owns the .partial file from reserve_partial until put_in_place has linked it, and its Drop removes the file when it is still there
- [x] #2 A removal that fails is reported with the path (returned on the success path, or logged), not discarded
- [x] #3 The backup tests pass unchanged, and a new test drops the backup future after the partial is reserved and asserts no .partial file is left

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
A `Partial` guard owns the reserved file from `reserve_partial` to `put_in_place`; its `Drop` removes it synchronously. A removal that fails is logged by `Drop` with the path (`tracing::warn!`), never returned in place of the error being reported and never panicking. Logged rather than returned on the success path on purpose: once `dest` is linked the backup did succeed, so `Error::Backup` would misreport it. One existing white-box test changed by one call (`put_in_place` now takes the guard by value) and asserts the same thing through `partials()`; its assertions are otherwise unchanged. New tests: `a_backup_dropped_mid_copy_leaves_no_partial_file` (polls the future by hand until the partial is reserved, then drops it) and `a_partial_that_cannot_be_removed_is_named`.
<!-- SECTION:NOTES:END -->
