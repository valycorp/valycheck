---
id: TASK-0214
title: 'API-14: AlertStore trait methods return Result with no # Errors section'
status: To Do
assignee: []
created_date: '2026-12-04 23:48'
updated_date: '2026-12-05 10:16'
labels:
  - code-review-rust
  - api
dependencies: []
parent_task_id: 'TASK-0226'
modified_files:
  - crates/notify/src/dispatch.rs
priority: low
ordinal: 1000
dedup_key: 'API-14:crates/notify/src/dispatch.rs:AlertStore'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/dispatch.rs:71, crates/notify/src/dispatch.rs:77, crates/notify/src/dispatch.rs:81, crates/notify/src/dispatch.rs:86, crates/notify/src/dispatch.rs:92`

**What**: The public trait `AlertStore` has five methods returning `valycheck_store::Result<_>` (`save_alert`, `open_alerts`, `latest_alerts`, `record_send`, `last_sends`), each documented with a one-line summary and no `# Errors` section. The sibling `Notifier::notify` has one. `clippy::missing_errors_doc` does not see these because they return `impl Future`.

**Why it matters**: An implementor cannot tell from the trait what a returned error means to the dispatcher. It matters here: the dispatcher logs every store error and carries on (dispatch.rs:433-459, 511, 569), so a failed `save_alert` leaves the alert updated in memory only and `DispatchHandle::resolve` still reports it stored, and a failed `open_alerts` at start silently drops every open alert. That contract is written nowhere.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Each `AlertStore` method has a `# Errors` section saying when it fails and what the dispatcher does with the failure (logged, state kept in memory, not retried)
- [ ] #2 `DispatchHandle::resolve` docs match what happens when the store write fails
<!-- AC:END -->
