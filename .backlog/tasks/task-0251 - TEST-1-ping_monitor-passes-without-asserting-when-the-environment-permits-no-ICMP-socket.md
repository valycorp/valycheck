---
id: TASK-0251
title: 'TEST-1: ping_monitor passes without asserting when the environment permits no ICMP socket'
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
  - tests/e2e/kinds.rs
priority: low
ordinal: 1000
dedup_key: 'TEST-1:tests/e2e/kinds.rs:ping_monitor'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `tests/e2e/kinds.rs:120-129` (`ping_monitor`)

**What**: When the first ping beat's reason starts with `not permitted`, the test prints `skipped: this environment permits no ICMP socket` and returns. It is reported green with no assertion made. Everywhere the environment has neither an unprivileged ICMP socket nor `CAP_NET_RAW`, the end-to-end ping path (config, scheduler, check, stored beat) is not verified at all. Same shape as TASK-0070 fixed in the checks crate.

**Why it matters**: A green run says nothing about whether the ping path ran. A regression in it (a config the ping check stops accepting, a scheduler change) is invisible on exactly the runners without ICMP, and the skip is one `eprintln!` line in captured output.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The test does not pass silently: either it always asserts something that holds without a socket (the ping monitor is started, and a beat carrying the `not permitted` reason is stored with health Down), or it returns early only after asserting that the reason is the capability error, and says so in a way the report shows

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
tests/e2e/kinds.rs: without an ICMP socket the test asserts the beat is down with the capability error (ping_group_range and CAP_NET_RAW in the reason), expects Down beats and the logged transition through the harness, and prints that the path was verified down, not up. That branch was exercised on this host by temporarily forcing the check's capability error (reverted).
<!-- SECTION:NOTES:END -->
