---
id: TASK-0166
title: 'VER-8: web and checks still spell PingCheck count as NonZeroU8'
status: Done
assignee: []
created_date: '2026-12-01 22:26'
updated_date: '2026-12-02 20:05'
labels:
  - code-review-rust
  - idioms
dependencies: []
parent_task_id: 'TASK-0176'
modified_files:
  - crates/web/src/manage/form.rs
  - crates/checks/src/ping.rs
  - crates/web/src/metrics/tests.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/manage/form.rs:14`, `crates/checks/src/ping.rs:134`, `crates/web/src/metrics/tests.rs:111`

**What**: TASK-0113 respelled `PingCheck::count` as `NonZero<u8>` in valycheck-core. Its users in other crates still name the `std::num::NonZeroU8` alias (the form's imports and doc link, the ping and metrics tests).

**Why it matters**: VER-8: `NonZero<u8>` is the preferred spelling; the alias is the same type, so this is spelling only, but the crate now mixes both for one field.

**Origin**: discovered during TASK-0158 while fixing TASK-0113.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 No NonZeroU8 alias remains in the workspace; NonZero<u8> is used instead

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
NonZeroU8 respelled as NonZero<u8> in crates/web/src/manage/form.rs (import, doc link, defaults), crates/checks/src/ping.rs (import, fn signatures, tests) and crates/web/src/metrics/tests.rs; rg finds no NonZeroU8 left in the workspace.
<!-- SECTION:NOTES:END -->
