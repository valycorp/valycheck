---
id: TASK-0097
title: 'TEST-23: tests/cli.rs clears a stale hard-coded list of VALYCHECK_* variables, so ambient environment leaks into the binary under test'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:37'
labels:
  - code-review-rust
  - test-quality
dependencies: []
parent_task_id: 'TASK-0153'
modified_files:
  - tests/cli.rs
priority: medium
ordinal: 1000
dedup_key: 'TEST-23:tests/cli.rs:run'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `tests/cli.rs:6-15`, `tests/cli.rs:21-23`

**What**: `run` removes only the eight names in `VARS` before spawning the binary. `VALYCHECK_DATABASE_URL`, `VALYCHECK_BACKUP_INTERVAL` and `VALYCHECK_BACKUP_KEEP` (all read by `Settings`) are missing, and any variable added later will be too. With `VALYCHECK_DATABASE_URL` set in the developer's or CI's environment, `scheduled_backups_need_sqlite` fails at `run(&[], &["--backup-interval=1d"])`. The e2e harness already does this correctly by removing every variable with the `VALYCHECK_` prefix (`tests/e2e/harness.rs:77-79`).

**Why it matters**: The tests' outcome depends on the invoking shell; the list is a second copy of the settings that silently goes stale.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 run removes every VALYCHECK_* variable of the inherited environment (as tests/e2e/harness.rs does) instead of a fixed list
- [x] #2 The VARS constant is gone

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.01; parent link cleared at triage so the finding can join a wave.

tests/cli.rs: valycheck() helper removes every inherited VALYCHECK_* variable, as tests/e2e/harness.rs does; VARS removed.

<!-- SECTION:NOTES:END -->
