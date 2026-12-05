---
id: TASK-0211
title: 'ERR-10: Public TryFrom<String> for HttpUrl has Error = String'
status: Done
assignee: []
created_date: '2026-12-04 23:48'
updated_date: '2026-12-05 10:25'
labels:
  - code-review-rust
  - err
dependencies: []
parent_task_id: 'TASK-0226'
modified_files:
  - crates/notify/src/receiver.rs
priority: low
ordinal: 1000
dedup_key: 'ERR-10:crates/notify/src/receiver.rs:TryFrom<String> for HttpUrl'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/receiver.rs:194-195`

**What**: `impl TryFrom<String> for HttpUrl` (receiver.rs:194) declares `type Error = String`. `HttpUrl` is re-exported from the crate root and this impl is its only constructor, so the crate's public API returns `Result<HttpUrl, String>`.

**Why it matters**: Callers cannot match on the failure or tell a bad scheme from a missing host without parsing prose, and a `String` is not `std::error::Error`, so it cannot join an error chain. The same crate defines typed errors where a value is built outside serde (`MatcherError`, `LabelNameError`, `WindowError`).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `HttpUrl`'s fallible constructor returns a dedicated error type implementing `std::error::Error` and `Display` (serde `try_from` keeps working through `Display`)
- [x] #2 Existing config-error tests still see a message naming the problem

<!-- AC:END -->
