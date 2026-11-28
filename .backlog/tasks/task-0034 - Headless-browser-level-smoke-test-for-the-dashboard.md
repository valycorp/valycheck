---
id: TASK-0034
title: 'Headless browser-level smoke test for the dashboard'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
labels:
  - phase-2
  - integration
dependencies:
  - TASK-0031
  - TASK-0032
  - TASK-0033
  - TASK-0027
parent_task_id: 'TASK-0003'
modified_files:
  - tests/smoke.rs
priority: medium
ordinal: 1000
dedup_key: 'plan-p2-smoke'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Start the real binary on an ephemeral port with a temp data dir; drive with a headless client (reqwest + cookie store + scraper is enough; no browser needed unless htmx behaviour must be checked). Flow: set password, login, create monitor against a fixture server, see it go Up, pause, delete.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Smoke test runs in `ops qa`
<!-- AC:END -->
