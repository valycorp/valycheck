---
id: TASK-0308
title: 'code-review-plan-wave38'
status: Done
assignee: []
created_date: '2026-12-05 20:30'
updated_date: '2026-12-06 09:48'
labels:
  - code-review-wave
dependencies:
  - TASK-0289
  - TASK-0293
  - TASK-0294
  - TASK-0295
modified_files:
  - crates/web/src/alerts.rs
  - crates/web/src/auth.rs
  - crates/web/src/auth/second_factor.rs
  - crates/web/src/detail.rs
  - crates/web/src/lib.rs
  - crates/web/src/list.rs
  - crates/web/src/maintenance.rs
  - crates/web/src/manage.rs
  - crates/web/src/tokens.rs
  - crates/web/src/views/account.rs
  - crates/web/src/views/alerts.rs
  - crates/web/src/views/charts.rs
  - crates/web/src/views/layout.rs
  - crates/web/src/views/maintenance.rs
  - crates/web/src/views/mod.rs
  - crates/web/src/views/monitor_detail.rs
  - crates/web/src/views/monitors.rs
  - crates/web/src/views/tokens.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Web: views, shared helpers and response headers
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
Two format_percent helpers drifted apart, and the charts copy rounds 99.999% uptime to 100.00% (TASK-0289). The internal-error page mapping is copied into six modules and the timestamp formatter into four (TASK-0293). The page showing new recovery codes is sent without no-store, unlike the page showing a new API token (TASK-0294; it and TASK-0293 each add a small shared helper to views, so they land together). The CSP constant doc cites the plan entry and its date (TASK-0295).
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: TASK-0307 (crates/web/src/alerts.rs, crates/web/src/auth.rs, crates/web/src/lib.rs, crates/web/src/list.rs, crates/web/src/tokens.rs)

Branch: code-review/TASK-0308
Worktree: /Users/rsvaleri/projects/.wave-TASK-0308

<!-- SECTION:NOTES:END -->
