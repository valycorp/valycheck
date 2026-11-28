---
id: TASK-0030
title: 'web: server-rendered SVG charts (uptime bars, sparkline)'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
labels:
  - phase-2
  - web
  - ui
dependencies:
  - TASK-0016
  - TASK-0009
parent_task_id: 'TASK-0003'
modified_files:
  - crates/web/src/views/charts.rs
priority: medium
ordinal: 1000
dedup_key: 'plan-p2-svg'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Pure maud functions turning rollup buckets into SVG: uptime bar strip (colour per bucket status, tooltip via <title>) and response-time sparkline. No JS. Reused by status pages and badges (phase 5).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 insta snapshots for empty, all-up, mixed, and gaps data
- [ ] #2 Output is valid SVG (parsed in test)
<!-- AC:END -->
