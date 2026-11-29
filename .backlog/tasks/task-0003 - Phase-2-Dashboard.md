---
id: TASK-0003
title: 'Phase 2: Dashboard'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 15:04'
labels:
  - phase-2
  - epic
dependencies: []
modified_files: []
priority: high
ordinal: 1000
dedup_key: 'plan-E2'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Umbrella for phase 2: login, monitor list with live status (SSE), detail page with beats + uptime bars + sparkline, add/edit/pause/delete.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Monitors can be managed from a browser
- [x] #2 axum handler tests + a headless smoke test pass

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
All children (TASK-0028..0034) Done. #1: monitors are added, edited, paused, resumed and deleted from the browser UI (TASK-0033), exercised end to end by the dashboard smoke test. #2: axum handler tests in crates/web plus the smoke test in tests/e2e/dashboard.rs pass in ops qa.
<!-- SECTION:NOTES:END -->
