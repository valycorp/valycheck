---
id: TASK-0386
title: 'DUP: web and notify duplicate the global-subscriber test log capture'
status: To Do
assignee: []
created_date: '2026-12-13 00:24'
updated_date: '2026-12-13 00:28'
labels:
  - code-review-rust
  - DUP
dependencies: []
parent_task_id: 'TASK-0387'
modified_files:
  - crates/web/src/lib.rs
  - crates/notify/src/dispatch/tests.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/lib.rs:420` (`test_support` Logs/ThreadLogs/CaptureGuard/capture_logs) and `crates/notify/src/dispatch/tests.rs:1086`

**What**: the web and notify crates now carry two near-identical copies of the thread-local log capture over one global tracing subscriber (TASK-0379 and TASK-0384). A shared test-util (a dev-dependency crate or a `test-util` feature) would hold it once.

**Why it matters**: a future fix to the capture mechanism (e.g. level, interest rebuild) has to be made twice, and a third crate copying the old scoped `set_default` pattern would reintroduce the flake.

**Origin**: discovered during TASK-0385 while fixing TASK-0384.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 One shared implementation of thread-local log capture over a global subscriber is used by both web and notify tests
<!-- AC:END -->
