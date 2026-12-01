---
id: TASK-0131
title: 'ERR-1: /metrics/monitors drops the store error it turns into a 500'
status: To Do
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:06'
labels:
  - code-review-rust
  - idioms
dependencies: []
parent_task_id: 'TASK-0162'
modified_files:
  - crates/web/src/metrics.rs
priority: low
ordinal: 1000
dedup_key: 'ERR-1:crates/web/src/metrics.rs:monitors'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/metrics.rs:288-291`

**What**: `Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "cannot read the monitors\n")` discards the `valycheck_store::Error`. The sibling path `unavailable` (`metrics.rs:338-341`) logs its cause; this one does not. `exposition` (`:357-359`) likewise answers 500 for an encode failure without a log line.

**Why it matters**: A failing scrape shows up in Prometheus as a 500 with no matching line in valycheck's log.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Both 500 paths log their cause once with `tracing::error!`
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.06; parent link cleared at triage so the finding can join a wave.
<!-- SECTION:NOTES:END -->
