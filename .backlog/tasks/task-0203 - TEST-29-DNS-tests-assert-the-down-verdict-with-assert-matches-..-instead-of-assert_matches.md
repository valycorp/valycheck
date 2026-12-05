---
id: TASK-0203
title: 'TEST-29: DNS tests assert the down verdict with assert!(matches!(..)) instead of assert_matches!'
status: Done
assignee: []
created_date: '2026-12-04 23:48'
updated_date: '2026-12-05 10:30'
labels:
  - code-review-rust
  - test
dependencies: []
parent_task_id: 'TASK-0230'
modified_files:
  - crates/checks/src/dns.rs
priority: low
ordinal: 1000
dedup_key: 'TEST-29:crates/checks/src/dns.rs:tests'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/dns.rs:249 (silent_server_times_out), crates/checks/src/dns.rs:278 (hosts_file_does_not_answer_for_the_server)`

**What**: Both tests assert `assert!(matches!(outcome.verdict, Verdict::Down { .. }), "{outcome:?}")`, re-printing the value by hand to get a usable failure message. The workspace MSRV is 1.100, so std's `assert_matches!` (stable since 1.96) does this itself.

**Why it matters**: The hand-rolled form only gives a useful failure because each call remembers to add the `{outcome:?}` message; `assert_matches!` prints the actual value by construction and states the expected pattern in the failure.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Both assertions use `std::assert_matches!(outcome.verdict, Verdict::Down { .. })` (imported explicitly with `use std::assert_matches;`)
- [x] #2 No `assert!(matches!(..))` remains in `crates/checks/src/dns.rs`

<!-- AC:END -->
