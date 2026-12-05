---
id: TASK-0212
title: 'ERR-10: Public TryFrom<u8> for Retries has Error = String'
status: To Do
assignee: []
created_date: '2026-12-04 23:48'
updated_date: '2026-12-05 10:16'
labels:
  - code-review-rust
  - err
dependencies: []
parent_task_id: 'TASK-0226'
modified_files:
  - crates/notify/src/http.rs
priority: low
ordinal: 1000
dedup_key: 'ERR-10:crates/notify/src/http.rs:TryFrom<u8> for Retries'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/http.rs:65-66`

**What**: `impl TryFrom<u8> for Retries` (http.rs:65) declares `type Error = String`. `Retries` is public and this is the only way to build a non-default value, so the public API returns `Result<Retries, String>`.

**Why it matters**: A caller outside serde (a UI form, a test in another crate) gets an untyped string it can only display, not an error value it can match or chain.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 `Retries::try_from` returns a typed error (carrying the rejected value and `Retries::MAX`) that implements `std::error::Error`
- [ ] #2 The `retries_are_bounded` test asserts on the typed error rather than a substring
<!-- AC:END -->
