---
id: TASK-0334
title: 'CL-3: A SIGHUP reload swaps in the new config before the store sync succeeds, so a file monitor that could not be stored is never retried'
status: To Do
assignee: []
created_date: '2026-12-12 17:27'
updated_date: '2026-12-12 17:47'
labels:
  - code-review-rust
  - structure
dependencies: []
parent_task_id: 'TASK-0365'
modified_files:
  - src/scheduler.rs
  - src/config.rs
priority: medium
ordinal: 1000
dedup_key: 'CL-3:src/scheduler.rs:reload'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/scheduler.rs:819` (`reload`), `src/config.rs:583` (`config::reload`), `src/scheduler.rs:760` (`sync_file_monitors`)

**What**: `config::reload` replaces `*current` with the newly read file and returns the diff (`src/config.rs:584-587`). `scheduler::reload` then hands that diff to `sync_file_monitors`, which logs and skips every monitor it cannot store: an added monitor whose `upsert_file_monitor` or `set_state` fails (`src/scheduler.rs:770-781`), every added monitor when `store.states()` fails (`src/scheduler.rs:787-789`), and a changed monitor whose upsert fails (`src/scheduler.rs:795-797`). The same happens when `handle.send` fails part-way (`src/scheduler.rs:839-842`). By then `current` already holds the new file, so the running config claims monitors the store and the scheduler never got.

The next SIGHUP diffs the file against `current`, finds nothing changed, and logs "reloaded: no monitor changed" (`src/scheduler.rs:827-829`). The skipped monitor is not added, or keeps running its old definition, until its table is edited again or the process restarts (startup diffs against the store, `sync_at_startup`, so a restart does heal it).

**Why it matters**: A store that is briefly unavailable during one reload (a locked SQLite file, a Postgres failover) leaves a monitor from `valycheck.toml` silently unchecked. The operator's natural fix, sending SIGHUP again, reports success and changes nothing. The code assumes, without saying so, that applying a diff cannot fail after the config was swapped.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 A file monitor that sync_file_monitors could not store, or whose command could not be sent, is applied by the next SIGHUP without editing the file (for example by keeping it out of the running config, or by diffing against what was applied)
- [ ] #2 A test reloads with a store that fails the upsert once, reloads the same file again, and sees the monitor added or restarted
- [ ] #3 The reload log does not say 'no monitor changed' while a monitor from the file is still unapplied
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.01; parent link cleared at triage so the wave can own it.
<!-- SECTION:NOTES:END -->
