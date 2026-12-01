---
id: TASK-0093
title: 'ERR-4: Startup errors in app::run carry no context (listen address, signal handler)'
status: To Do
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:06'
labels:
  - code-review-rust
  - error-handling
dependencies: []
parent_task_id: 'TASK-0153'
modified_files:
  - src/app.rs
priority: low
ordinal: 1000
dedup_key: 'ERR-4:src/app.rs:run'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/app.rs:47`, `src/app.rs:49-53`

**What**: `TcpListener::bind(settings.listen).await?`, the three `signal(..)?` calls, `listener.local_addr()?` and `scheduler::sync_at_startup(..).await?` propagate their errors bare. `main` logs the result as `tracing::error!("{err}")`, so a port conflict reads `Address already in use (os error 48)` with no address and no statement of what was being done.

**Why it matters**: The most common startup failure of a server (port taken, privileged port) does not name the address it tried.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 A bind failure names the listen address
- [ ] #2 Signal-handler and startup-sync failures say what was being set up
- [ ] #3 tests/cli.rs or the e2e suite asserts the bind error names the address
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.01; parent link cleared at triage so the finding can join a wave.
<!-- SECTION:NOTES:END -->
