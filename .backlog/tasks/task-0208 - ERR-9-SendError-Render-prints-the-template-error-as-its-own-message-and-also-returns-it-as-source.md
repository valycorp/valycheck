---
id: TASK-0208
title: 'ERR-9: SendError::Render prints the template error as its own message and also returns it as source'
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
  - crates/notify/src/error.rs
priority: low
ordinal: 1000
dedup_key: 'ERR-9:crates/notify/src/error.rs:SendError'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/error.rs:53, crates/notify/src/error.rs:66`

**What**: `Display for SendError` writes the inner `TemplateError` verbatim for `Render` (error.rs:53, `e.fmt(f)`), and `Error::source` returns that same `TemplateError` (error.rs:66). Message and source are the same text.

**Why it matters**: Any chain-walking printer (the binary has one in src/config.rs:185, and anyhow-style `{:#}`) shows `invalid template: ...: invalid template: ...`. The crate already avoids this elsewhere on purpose (route.rs:103-105, `MatcherError::LabelName` keeps the cause in the message and out of `source`).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 For `SendError::Render`, the cause appears once in a walked error chain: either `source()` returns `None` for it (message carries the cause) or `Display` says only what this layer was doing and `source()` supplies the template error
- [x] #2 A test walks the chain of a `SendError::Render` and asserts the template message appears exactly once

<!-- AC:END -->
