---
id: TASK-0313
title: 'src/backup.rs says a backup cut short by shutdown leaves a .partial file, which the store''s guard now removes'
status: Done
assignee: []
created_date: '2026-12-06 08:57'
updated_date: '2026-12-06 15:10'
labels:
  - code-review-rust
  - readability
dependencies: []
parent_task_id: 'TASK-0321'
modified_files:
  - src/backup.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/backup.rs:107` (`scheduled`)

**What**: the doc of the scheduled-backup job says "A backup cut short by shutdown leaves only a `.partial` file, which the next run deletes". Since TASK-0282 the store's `Store::backup` owns its `.partial` file with a guard whose `Drop` removes it, so a backup whose future is dropped on a graceful shutdown no longer leaves one. Only a hard kill (`SIGKILL`, an abort, a panic while already panicking) does, and the rotation in `rotate` still deletes those.

**Why it matters**: the sentence describes the common case wrongly now, and it is the only place that explains why `rotate` deletes `.partial` files at all.

**Origin**: discovered during TASK-0306 while fixing TASK-0282. Not fixed in that wave because `src/backup.rs` belonged to a wave in flight (TASK-0247 under TASK-0297) when the fix was made.

<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The doc of `scheduled` says a `.partial` file is left only when the process dies without running the guard, such as a `SIGKILL`, and that the next run deletes those

<!-- AC:END -->
