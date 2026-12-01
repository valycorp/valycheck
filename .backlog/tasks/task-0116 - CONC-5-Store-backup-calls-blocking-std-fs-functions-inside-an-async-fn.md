---
id: TASK-0116
title: 'CONC-5: Store::backup calls blocking std::fs functions inside an async fn'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:33'
labels:
  - code-review-rust
  - idioms
dependencies: []
parent_task_id: 'TASK-0159'
modified_files:
  - crates/store/src/backup.rs
priority: low
ordinal: 1000
dedup_key: 'CONC-5:crates/store/src/backup.rs:Store::backup'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/backup.rs:36` (`try_exists`), `:43` (`remove_file`), `:49` (`remove_file`), `:52` (`rename`), `:53` (`remove_file`)

**What**: `pub async fn backup` runs `Path::try_exists`, `std::fs::remove_file` and `std::fs::rename` directly on the async executor. The scheduled backup (`src/backup.rs` `scheduled`) runs it on the main multi-thread runtime beside the scheduler and the web server.

**Why it matters**: Each call is short on a local disk, but the backup directory is operator-chosen and may be a network or slow mount, where a stalled metadata call parks a runtime worker. CONC-5 lists exactly these functions.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The filesystem calls in `Store::backup` go through `tokio::fs` or one `spawn_blocking` block
- [x] #2 Existing backup tests still pass through `ops test`

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.05; parent link cleared at triage so the finding can join a wave.

All filesystem calls in Store::backup go through tokio::fs (store crate gains tokio with the fs feature). Store backup tests pass under ops test.

<!-- SECTION:NOTES:END -->
