---
id: TASK-0049
title: 'web: SVG badges'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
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
- [ ] #1 insta SVG snapshots
- [ ] #2 Non-public monitor → 404
<!-- AC:END -->
