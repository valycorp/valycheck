---
id: TASK-0307
title: 'code-review-plan-wave37'
status: Done
assignee: []
created_date: '2026-12-05 20:30'
updated_date: '2026-12-06 09:50'
labels:
  - code-review-wave
dependencies:
  - TASK-0288
  - TASK-0290
  - TASK-0291
  - TASK-0292
modified_files:
  - crates/web/src/alerts.rs
  - crates/web/src/api.rs
  - crates/web/src/auth.rs
  - crates/web/src/lib.rs
  - crates/web/src/list.rs
  - crates/web/src/sse.rs
  - crates/web/src/status.rs
  - crates/web/src/tokens.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Web: state, sessions and request hot paths
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
Status pages and receivers are frozen config snapshots in AppState, so a SIGHUP reload never reaches them (TASK-0288). The root half of that finding, Receivers::replace keeping a removed receiver in src/app/alerting.rs, is named in the task but is not part of its scope. IDLE_TIMEOUT acts as 7 days from login, not an idle timeout (TASK-0290; decides between an idle timeout and an absolute week, and the plan text follows). Every API-token request writes last_used_at (TASK-0291). Each live monitor-list row re-reads a day of minutely rollups per beat per open list (TASK-0292; measure first).
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: TASK-0308 (crates/web/src/alerts.rs, crates/web/src/auth.rs, crates/web/src/lib.rs, crates/web/src/list.rs, crates/web/src/tokens.rs)

Branch: code-review/TASK-0307
Worktree: /Users/rsvaleri/projects/.wave-TASK-0307

<!-- SECTION:NOTES:END -->
