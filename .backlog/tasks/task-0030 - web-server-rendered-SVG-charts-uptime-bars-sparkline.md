---
id: TASK-0030
title: 'web: server-rendered SVG charts (uptime bars, sparkline)'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 10:59'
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
- [x] #1 insta snapshots for empty, all-up, mixed, and gaps data
- [x] #2 Output is valid SVG (parsed in test)

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Charts take a dense slice of views::charts::Bucket { start: Timestamp, rollup: core::Rollup }, one per span, gaps included: a span with no beats (Rollup::default()) renders as a grey no-data bar and breaks the sparkline. Bar colour: all up / some down (degraded) / all down / only excluded beats (maintenance or paused) / no data. Sparkline plots each bucket's avg latency scaled to the slowest bucket; an isolated point is a dot. SVGs are standalone (xmlns, fill attributes from the light palette of app.css, classes for CSS overrides), every element explicitly closed so they parse as XML (roxmltree dev-dependency). The caller (TASK-0032, TASK-0048/0049) fills gaps from the store's rollup rows.
<!-- SECTION:NOTES:END -->
