---
id: TASK-0384
title: 'TEST-21: web capture_logs relies on a scoped tracing subscriber whose callsite interest other test threads can disable'
status: Done
assignee: []
created_date: '2026-12-13 00:17'
updated_date: '2026-12-13 00:24'
labels:
  - code-review-rust
  - TEST
dependencies: []
parent_task_id: 'TASK-0385'
modified_files:
  - crates/web/src/lib.rs
priority: medium
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/lib.rs:463` (`test_support::capture_logs`)

**What**: `capture_logs` installs a thread-scoped subscriber with `tracing::subscriber::set_default`. While that is the only dispatcher registered, tracing-core computes a newly registered callsite's cached interest from the registering thread's default (its `JustOne` rebuilder), so another test thread that first reaches the same log line while capture is active caches `Interest::never` and the capturing test sees no event. This is the same cause as the notify flake fixed in TASK-0379 (crates/notify/src/dispatch/tests.rs now uses one global subscriber that forwards to a thread-local capture).

**Why it matters**: any web test asserting on captured logs can fail intermittently under the parallel test run, failing `ops verify` / `ops qa` at random.

**Origin**: discovered during TASK-0382 while fixing TASK-0379.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Log capture in web tests no longer depends on test order or callsite interest cached by other test threads
- [x] #2 Log-asserting web tests pass 50 consecutive runs of cargo test -p valycheck-web --lib

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Web test_support::capture_logs now installs one global subscriber (Once) whose writer forwards each line to the emitting thread-local capture, plus rebuild_interest_cache, mirroring TASK-0379 in notify. cargo test -p valycheck-web --lib passed 50/50 consecutive runs.
<!-- SECTION:NOTES:END -->
