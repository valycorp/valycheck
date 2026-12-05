---
id: TASK-0213
title: 'ERR-10: Public TryFrom<BTreeMap<String, String>> for Headers has Error = String'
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
  - crates/notify/src/webhook.rs
priority: low
ordinal: 1000
dedup_key: 'ERR-10:crates/notify/src/webhook.rs:TryFrom<BTreeMap<String, String>> for Headers'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/webhook.rs:36-37`

**What**: `impl TryFrom<BTreeMap<String, String>> for Headers` (webhook.rs:36) declares `type Error = String` and flattens `InvalidHeaderName` / `InvalidHeaderValue` into text with `map_err(|e| format!(...))` (webhook.rs:43, 45). `Headers` is public and this is its only non-empty constructor.

**Why it matters**: The public API returns `Result<Headers, String>`: the invalid-name and invalid-value cases cannot be told apart by a caller, and the underlying http error is lost as a `source`.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 `Headers::try_from` returns a typed error with one variant for an invalid header name and one for an invalid value (never echoing the header value), implementing `std::error::Error`
- [ ] #2 serde deserialization of `headers` still fails with a message naming the offending header name
<!-- AC:END -->
