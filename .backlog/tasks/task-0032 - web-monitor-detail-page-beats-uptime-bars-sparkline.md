---
id: TASK-0032
title: 'web: monitor detail page (beats, uptime bars, sparkline)'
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
  - TASK-0030
  - TASK-0021
parent_task_id: 'TASK-0003'
modified_files:
  - crates/web/src/views/monitor_detail.rs
priority: high
ordinal: 1000
dedup_key: 'plan-p2-detail'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Detail page: current health, recent beats table (paginated), uptime bars + sparkline for 24h/7d/30d from rollups, cert expiry for HTTP. Live updates via the same SSE stream.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Handler tests for detail with fixture data
- [ ] #2 Range switch uses rollup queries only
<!-- AC:END -->
