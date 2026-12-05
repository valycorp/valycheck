---
id: TASK-0219
title: 'DUP-1: Percent-encoding loop is written twice in the views, beside an unused-here percent-encoding dependency'
status: To Do
assignee: []
created_date: '2026-12-04 23:48'
updated_date: '2026-12-05 10:16'
labels:
  - code-review-rust
  - dup
dependencies: []
parent_task_id: 'TASK-0227'
modified_files:
  - crates/web/src/views/monitors.rs
  - crates/web/src/views/monitor_form.rs
priority: low
ordinal: 1000
dedup_key: 'DUP-1:crates/web/src/views/monitors.rs:monitor_path'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/views/monitors.rs:133-144 (encode), crates/web/src/views/monitor_form.rs:22-32 (monitor_path)`

**What**: `views::monitors::encode` and `views::monitor_form::monitor_path` contain the same seven-line loop: for each byte, push it when `is_ascii_alphanumeric() || b"-._~".contains(&byte)`, else `write!(out, "%{byte:02X}")`. They differ only in the string they start from. The crate already depends on `percent-encoding` (used in auth/totp.rs:71), which expresses the same unreserved set as an `AsciiSet`.

**Why it matters**: Two copies of an escaping routine that guards URL construction from free-text monitor ids and label matchers can drift apart: a fix to the allowed set in one is silently missed in the other, and one of them builds every `/monitors/{id}` and `/badge/{id}` link.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 One helper (or one `percent_encoding::AsciiSet` constant used with `utf8_percent_encode`) encodes a path segment or query value; `monitor_path` and `ListView::url` both call it
- [ ] #2 Existing tests for `monitor_path`, `badge_path` and `ListView::url` round-tripping pass unchanged
<!-- AC:END -->
