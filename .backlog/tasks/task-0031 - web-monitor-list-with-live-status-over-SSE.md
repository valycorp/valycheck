---
id: TASK-0031
title: 'web: monitor list with live status over SSE'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
labels:
  - phase-2
  - web
  - ui
dependencies:
  - TASK-0029
  - TASK-0028
  - TASK-0023
parent_task_id: 'TASK-0003'
modified_files:
  - crates/web/src/views/monitors.rs
  - crates/web/src/sse.rs
priority: high
ordinal: 1000
dedup_key: 'plan-p2-list'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
List page grouped by labels, status pill, last latency, uptime 24h. axum `Sse` endpoint subscribing to the scheduler broadcast; htmx SSE extension swaps per-monitor rows. Handle lagged broadcast receivers (resend snapshot).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Handler test for list HTML
- [ ] #2 SSE test: a published beat arrives as an event; lagged receiver recovers
<!-- AC:END -->
