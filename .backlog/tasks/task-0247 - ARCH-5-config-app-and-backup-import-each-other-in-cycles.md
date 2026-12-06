---
id: TASK-0247
title: 'ARCH-5: config, app and backup import each other in cycles'
status: Done
assignee: []
created_date: '2026-12-05 20:08'
updated_date: '2026-12-06 08:28'
labels:
  - code-review-rust
  - architecture
dependencies: []
parent_task_id: 'TASK-0297'
modified_files:
  - src/config.rs
  - src/app.rs
  - src/backup.rs
priority: low
ordinal: 1000
dedup_key: 'ARCH-5:src/config.rs:Settings'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/config.rs:28` and `src/config.rs:230`; `src/app.rs:36` and `src/app.rs:44`; `src/backup.rs:25` and `src/backup.rs:99`

**What**: `config` imports `crate::app` (for `DB_FILE`) and `crate::backup::BackupSettings`. `app` imports `crate::config` (`Settings`, `FileConfig`). `backup` imports `crate::config` (`Retention`, `Settings`) and `crate::app::open_existing_sqlite`. Two cycles: `config` with `app`, and `config` with `backup`.

**Why it matters**: The database file's name is part of the settings (`Settings::database` joins it) but lives in the wiring module, and the duration type the backup settings parse lives in the config module that imports the backup settings. Each import is one line, so the cycle is cheap to break now and expensive later, when `app` wants something from `backup` or `backup` something from `app`.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The root modules depend on each other one way: `DB_FILE` sits with `Settings::database` in `config` (or in a small paths item that both read), the duration type behind `BackupSettings` does not come from the module that imports `BackupSettings`, and `backup::once` opens its store without going through `app`
- [x] #2 No module of the root crate imports a module that, directly or through another, imports it

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
`DB_FILE` moved from app to config, beside `Settings::database`. `BackupSettings` and `Every` moved from backup to config (they are clap flag types, and config owns `Retention`), with their two tests moved to src/config/tests.rs. `open_existing_sqlite` moved from app to backup with its test, and `main` calls `backup::open_existing_sqlite` for disable-totp. The root crate graph is now config -> nothing; backup -> config; scheduler -> config; control -> scheduler; app -> backup, config, control, jobs, maintenance, scheduler. Follow-up on where the two openers belong: TASK-0311.
<!-- SECTION:NOTES:END -->
