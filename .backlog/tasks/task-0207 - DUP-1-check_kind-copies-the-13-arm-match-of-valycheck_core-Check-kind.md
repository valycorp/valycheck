---
id: TASK-0207
title: 'DUP-1: check_kind copies the 13-arm match of valycheck_core::Check::kind'
status: Done
assignee: []
created_date: '2026-12-04 23:48'
updated_date: '2026-12-05 10:25'
labels:
  - code-review-rust
  - dup
dependencies: []
parent_task_id: 'TASK-0226'
modified_files:
  - crates/notify/src/alert.rs
priority: medium
ordinal: 1000
dedup_key: 'DUP-1:crates/notify/src/alert.rs:check_kind'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/alert.rs:128`

**What**: `check_kind` (alert.rs:128-144) is a line-for-line copy of the public `valycheck_core::Check::kind` (crates/core/src/check.rs:75): the same 13 match arms returning the same config names. `alert_labels` (alert.rs:121) calls the private copy for the `kind` label, while crates/web already calls `monitor.check.kind()` for the same value.

**Why it matters**: Two sources of truth for the `kind` label value. The label is part of every alert fingerprint, so a rename applied to only one copy changes fingerprints (duplicate notifications after an upgrade) or makes the alert label disagree with the `kind` shown by /metrics and the UI. Every new check kind must be added twice.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `alert_labels` takes the kind from `monitor.check.kind()` and the private `check_kind` function is removed
- [x] #2 The pinned fingerprint test `fingerprint_is_stable_across_restarts` still passes unchanged

<!-- AC:END -->
