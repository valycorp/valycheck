---
id: TASK-0379
title: 'TEST-21: a_muted_alert_is_logged_as_muted_once_not_at_every_recheck fails intermittently under the parallel notify test run'
status: To Do
assignee: []
created_date: '2026-12-13 00:08'
updated_date: '2026-12-13 00:13'
labels:
  - code-review-rust
  - TEST
dependencies: []
parent_task_id: 'TASK-0382'
modified_files:
  - crates/notify/src/dispatch/tests.rs
priority: medium
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/dispatch/tests.rs:1110` (`a_muted_alert_is_logged_as_muted_once_not_at_every_recheck`)

**What**: The test fails intermittently (2 of 12 runs of `cargo test -p valycheck-notify --lib`, panicking at the `logs.count("alert muted by a maintenance window") == 1` assertion at line 1125), and passes when run again. It captures logs through a thread-local `tracing::subscriber::set_default`; tracing caches each callsite's interest globally, so another test thread registering the same callsite while no subscriber wants it can leave the event disabled here (or the count off), depending on test order and timing.

**Why it matters**: `ops verify` and `ops qa` run the workspace tests, so a flaky test fails gates at random and teaches people to re-run instead of read failures.

**Origin**: discovered during TASK-0374 while running the notify tests for TASK-0367; the failure does not involve receiver parsing.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 The test passes 50 consecutive runs of cargo test -p valycheck-notify --lib
- [ ] #2 The log capture no longer depends on test order or callsite interest cached by other tests
<!-- AC:END -->
