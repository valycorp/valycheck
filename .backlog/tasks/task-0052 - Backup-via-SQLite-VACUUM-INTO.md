---
id: TASK-0052
title: 'Backup via SQLite VACUUM INTO'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 15:08'
labels:
  - phase-6
  - store
  - ops
dependencies:
  - TASK-0020
parent_task_id: 'TASK-0007'
modified_files: []
priority: medium
ordinal: 1000
dedup_key: 'plan-p6-backup'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`valycheck backup <path>` subcommand and optional scheduled backup into the data dir with rotation. Document restore.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Backup of a live DB opens and passes integrity_check

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Implemented on feat/backup. Store::backup in crates/store/src/backup.rs (VACUUM INTO a .partial file, then rename; refuses an existing file via new Error::Backup variant). src/backup.rs holds the CLI (backup::once) and the scheduled job (backup::spawn, one-line hook in src/app.rs after the upkeep spawn). Settings: BackupSettings (clap Args) flattened into Settings in src/config.rs, plus Command::Backup and two summary lines (backup_interval, backup_keep) -- small additive edits to config.rs, which TASK-0040 owns. The scheduled job is spawned, not joined: on shutdown it stops at the cancellation token; a backup cut short leaves a .partial the next run deletes. The CLI opens the store with Store::open, so it runs pending migrations on the data-dir database (a no-op when the server already ran). README documents backup and restore.
<!-- SECTION:NOTES:END -->
