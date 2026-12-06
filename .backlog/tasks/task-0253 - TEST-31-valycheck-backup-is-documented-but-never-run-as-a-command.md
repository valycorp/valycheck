---
id: TASK-0253
title: 'TEST-31: valycheck backup is documented but never run as a command'
status: Done
assignee: []
created_date: '2026-12-05 20:08'
updated_date: '2026-12-05 20:47'
labels:
  - code-review-rust
  - test
dependencies: []
parent_task_id: 'TASK-0298'
modified_files:
  - tests/cli.rs
  - src/backup.rs
priority: low
ordinal: 1000
dedup_key: 'TEST-31:tests/cli.rs:valycheck'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `tests/cli.rs`; `src/backup.rs:94-103` (`once`)

**What**: The README documents `valycheck backup <path>`. The only tests of it call `backup::once` in process (`src/backup.rs:352-374`). `tests/cli.rs` runs only `--check-config`, and `tests/e2e` runs `admin set-password` and `admin disable-totp` as processes, never `backup`. The command's own surface is untested: parsing of the positional path, exit code 0 with `backed up to ...` on stdout, and a non-zero exit with `valycheck: ...` on stderr for an existing destination, a missing database or a Postgres store.

**Why it matters**: A CLI's real interface is the binary. `backup` is the documented recovery path, and nothing asserts what a script sees: the exit status, the stream and the message.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A test under `tests/` runs `valycheck backup <path>` as a process against a sandbox data directory and asserts that success prints `backed up to <path>` on stdout, nothing on stderr, and exits 0
- [x] #2 The same test asserts that an existing destination, a missing database and `--database-url` each exit non-zero with the reason on stderr and nothing on stdout, and that the copy opens as a store

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
tests/cli.rs: backup_copies_the_database_as_a_command runs valycheck backup as a process: the missing positional (usage, exit 2), a missing database, a successful copy (stdout, empty stderr, exit 0, the copy opens as a store and holds the admin account), an existing destination and --database-url (reason on stderr, nothing on stdout, exit 1). src/backup.rs needed no change.
<!-- SECTION:NOTES:END -->
