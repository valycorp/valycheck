---
id: TASK-0041
title: 'web: alerts page, send history and test-send button'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
labels:
  - phase-3
  - web
  - ui
dependencies:
  - TASK-0036
  - TASK-0038
  - TASK-0039
  - TASK-0029
  - TASK-0028
parent_task_id: 'TASK-0004'
modified_files:
  - crates/web/src/views/alerts.rs
priority: medium
ordinal: 1000
dedup_key: 'plan-p3-ui'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Alerts page: firing / resolved / history, live via SSE from the same Alert stream. Receivers page (read-only, from TOML) with "send test" (htmx POST) and per-receiver send history.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Handler tests for alerts list and test-send (fake receiver)
- [ ] #2 SSE pushes new alerts
<!-- AC:END -->
