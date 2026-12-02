---
id: TASK-0094
title: 'CONC-5: Scheduled backups and SIGHUP reload do blocking std::fs I/O on the async runtime'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:20'
labels:
  - code-review-rust
  - concurrency
dependencies: []
parent_task_id: 'TASK-0152'
modified_files:
  - src/backup.rs
  - src/config.rs
  - src/scheduler.rs
priority: low
ordinal: 1000
dedup_key: 'CONC-5:src/backup.rs:run_once'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/backup.rs:170` (calls `rotate`: `src/backup.rs:191`, `src/backup.rs:202`), `src/backup.rs:179`, `src/scheduler.rs:642` (calls `config::reload` -> `FileConfig::load`: `src/config.rs:301`)

**What**: The async `run_once` calls the synchronous `rotate` (`read_dir`, a `remove_file` per expired backup) and `backup_into` calls `std::fs::create_dir_all` directly on a runtime worker. The async `scheduler::reload`, run from `Reloader::run` on SIGHUP, reads and parses `valycheck.toml` with `std::fs::read_to_string` the same way.

**Why it matters**: The data directory may sit on slow or network storage; a blocked worker delays monitor ticks and inflates the scheduler-lag metric. Low because the calls are infrequent and small.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Filesystem work in backup_into/rotate and the reload read run through tokio::fs or spawn_blocking
- [x] #2 Existing backup and reload tests still pass

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.01; parent link cleared at triage so the finding can join a wave.

Fixed in wave TASK-0152: backup_into/rotate use tokio::fs (root crate tokio gains the fs feature); config::reload is async and reads through FileConfig::read (tokio::fs). open_store also uses tokio::fs::create_dir_all.

<!-- SECTION:NOTES:END -->
