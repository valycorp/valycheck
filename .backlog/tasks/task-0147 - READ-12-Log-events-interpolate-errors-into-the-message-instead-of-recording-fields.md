---
id: TASK-0147
title: 'READ-12: Log events interpolate errors into the message instead of recording fields'
status: To Do
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:06'
labels:
  - code-review-rust
  - structure
dependencies: []
parent_task_id: 'TASK-0162'
modified_files:
  - crates/web/src/sse.rs
  - crates/web/src/api.rs
  - crates/web/src/tokens.rs
  - crates/web/src/badge.rs
  - crates/web/src/status.rs
  - crates/web/src/metrics.rs
  - crates/web/src/list.rs
  - crates/web/src/detail.rs
  - crates/web/src/alerts.rs
  - crates/web/src/maintenance.rs
priority: low
ordinal: 1000
dedup_key: 'READ-12:crates/web/src/sse.rs:tracing-calls'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/sse.rs:123`, `:137`; `crates/web/src/api.rs:98`, `:127`; `crates/web/src/tokens.rs:183`; `crates/web/src/badge.rs:64`; `crates/web/src/status.rs:140`; `crates/web/src/metrics.rs:339`; `crates/web/src/list.rs:48`; `crates/web/src/detail.rs:120`, `:252`, `:269`; `crates/web/src/alerts.rs:120`, `:185`, `:240`; `crates/web/src/maintenance.rs:108`, `:181`

**What**: Every `tracing::error!`/`warn!` in the crate formats its cause positionally into the message (`"cannot list monitors: {e}"`, `"cannot render status page {slug}: {e}"`). A few already carry one named field (`monitor = %id`, `receiver = %..`) but still bake the error into the text.

**Why it matters**: The error and identifiers such as the slug cannot be filtered or grouped on by a log collector; each distinct error text is a distinct message.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Each listed call records the cause as a field (`error = %e`) and identifiers (`slug`, `monitor`, `receiver`) as fields, with a constant message
- [ ] #2 No call passes a preformatted `format!` string into a tracing macro
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.06; parent link cleared at triage so the finding can join a wave.
<!-- SECTION:NOTES:END -->
