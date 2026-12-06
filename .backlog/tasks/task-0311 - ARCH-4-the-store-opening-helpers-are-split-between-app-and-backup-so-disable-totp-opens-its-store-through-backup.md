---
id: TASK-0311
title: 'ARCH-4: the store-opening helpers are split between app and backup, so disable-totp opens its store through backup'
status: To Do
assignee: []
created_date: '2026-12-06 08:28'
updated_date: '2026-12-06 15:05'
labels:
  - code-review-rust
  - architecture
dependencies: []
parent_task_id: 'TASK-0321'
modified_files:
  - src/backup.rs
  - src/main.rs
  - src/app.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/backup.rs:122` (`open_existing_sqlite`); `src/main.rs:132` (`disable_totp`); `src/app.rs:173` (`open_store`)

**What**: Breaking the `backup` -> `app` cycle for TASK-0247 moved `open_existing_sqlite` out of `app` into `backup`, its first user. `main`'s `disable-totp` command now calls `backup::open_existing_sqlite` to open a store, while `set-password` calls `app::open_store`: the two ways to open the store live in two unrelated modules, and one command reads as if it depended on backups. The import graph is acyclic and every caller works; this is about where the helpers belong, not a defect.

**Why it matters**: A third command that works on an existing store would have to pick one module arbitrarily, and `backup` accumulating generic store wiring is how the next cycle starts. Moving `open_existing_sqlite` to a neutral owner (beside `Settings::database` in a small I/O module, or together with `open_store`) was out of TASK-0247's file scope (it would have needed a new module).

**Origin**: discovered during TASK-0297 while fixing TASK-0247.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 The two store-opening helpers (`open_store`, `open_existing_sqlite`) have one owner that is neither a command nor the scheduler wiring, and `main.rs` calls both from there
- [ ] #2 No module of the root crate imports a module that, directly or through another, imports it (the TASK-0247 graph stays acyclic)

<!-- AC:END -->
