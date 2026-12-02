---
id: TASK-0163
title: 'TEST-21: unanswered_connect_times_out panics when a connect to the full accept queue is refused instead of hanging'
status: Done
assignee: []
created_date: '2026-12-01 22:16'
updated_date: '2026-12-02 20:05'
labels:
  - code-review-rust
  - test
dependencies: []
parent_task_id: 'TASK-0176'
modified_files:
  - crates/checks/src/tcp.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/tcp.rs:57` (`unanswered_connect_times_out`)

**What**: The test fills a listen(1) accept queue by connecting until one attempt hangs, and unwraps every completed connect (`held.push(stream.unwrap())`, line 65). On macOS, under parallel test load, a connect to the full queue can return an error (refused/reset) instead of hanging, so the test panics at the unwrap. `ops test` failed here on 2026-12-01 in the TASK-0156 worktree with no change to crates/checks.

**Why it matters**: TEST-21 / flakiness: the workspace test gate fails for reasons unrelated to the change under test, depending on the OS's backlog behaviour and machine load.

**Origin**: discovered during TASK-0156 while running ops test for TASK-0090.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The test passes or skips deterministically when the OS refuses rather than drops connects to a full accept queue

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
The connect loop now matches on the timeout result: a completed connect is held, a refused/reset connect skips the test at run time (eprintln 'skipped: ...', as the ping loopback test does), and only a hang ends the probe. If the probe hung but the check's own connect is then refused, the test also skips after asserting the reason is a connect failure; any other reason still fails.
<!-- SECTION:NOTES:END -->
