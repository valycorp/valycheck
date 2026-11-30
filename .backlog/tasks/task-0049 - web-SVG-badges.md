---
id: TASK-0049
title: 'web: SVG badges'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 16:34'
labels:
  - phase-5
  - web
  - public
dependencies:
  - TASK-0030
  - TASK-0021
parent_task_id: 'TASK-0006'
modified_files: []
priority: low
ordinal: 1000
dedup_key: 'plan-p5-badges'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`/badge/{monitor}/status.svg`, `/uptime/{range}.svg`, `/response.svg`: shields-style SVG. Opt-in per monitor (public flag) so names are not enumerable.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 insta SVG snapshots
- [x] #2 Non-public monitor → 404

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Opt-in is Monitor.badges (toml badges = true, UI checkbox Public badges, column monitors.badges via migration 0006). Routes /badge/<id>/status.svg, /badge/<id>/uptime/{24h,7d,30d,1y}.svg, /badge/<id>/response.svg. Snapshots in crates/web/src/views/snapshots/*badge*; private or unknown monitors get an identical 404 (badge::tests). ops verify and ops qa green.
<!-- SECTION:NOTES:END -->
