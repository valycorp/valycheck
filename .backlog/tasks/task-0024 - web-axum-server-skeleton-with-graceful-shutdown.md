---
id: TASK-0024
title: 'web: axum server skeleton with graceful shutdown'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
labels:
  - phase-1
  - web
dependencies:
  - TASK-0009
parent_task_id: 'TASK-0002'
modified_files:
  - crates/web/src/lib.rs
priority: high
ordinal: 1000
dedup_key: 'plan-p1-web'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Minimal `crates/web`: router builder taking an `AppState` (store pool, scheduler command tx, broadcast rx factory), tracing layer, `/healthz`, graceful shutdown hook. Phase 2 adds auth and views on top; phase 1 needs it for push and metrics.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Router has handler tests via tower::ServiceExt::oneshot
- [ ] #2 Server shuts down on the cancellation token
<!-- AC:END -->
