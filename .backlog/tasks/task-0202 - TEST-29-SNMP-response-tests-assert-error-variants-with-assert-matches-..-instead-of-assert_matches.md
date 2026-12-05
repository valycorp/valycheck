---
id: TASK-0202
title: 'TEST-29: SNMP response tests assert error variants with assert!(matches!(..)) instead of assert_matches!'
status: To Do
assignee: []
created_date: '2026-12-04 23:48'
updated_date: '2026-12-05 10:16'
labels:
  - code-review-rust
  - test
dependencies: []
parent_task_id: 'TASK-0230'
modified_files:
  - crates/checks/src/snmp.rs
priority: low
ordinal: 1000
dedup_key: 'TEST-29:crates/checks/src/snmp.rs:tests::unusable_responses_say_why'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/snmp.rs:548, crates/checks/src/snmp.rs:552, crates/checks/src/snmp.rs:556, crates/checks/src/snmp.rs:558`

**What**: Four assertions use the hand-rolled `assert!(matches!(response(..), Err(Error::OtherRequest | Error::Malformed)))` form. Three of them carry no message, so a failure prints only `assertion failed: matches!(..)` without the value actually returned. The workspace MSRV is 1.100, so std's `assert_matches!` (stable since 1.96) is available.

**Why it matters**: On failure the test does not say which error (or which `Ok` value) `response` produced, so a regression in the BER reader has to be reproduced under a debugger or with an added print; `assert_matches!` prints the `Debug` of the actual value.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 The four assertions use `std::assert_matches!` (imported explicitly with `use std::assert_matches;`), keeping the `{len}` message on the truncation loop
- [ ] #2 No `assert!(matches!(..))` remains in `crates/checks/src/snmp.rs`
<!-- AC:END -->
