---
id: TASK-0024
title: 'web: axum server skeleton with graceful shutdown'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-28 22:00'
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
- [x] #1 Router has handler tests via tower::ServiceExt::oneshot
- [x] #2 Server shuts down on the cancellation token

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
AppState is an empty #[non_exhaustive] struct for now (store, scheduler tx and broadcast join it in later tasks). serve takes an already-bound tokio TcpListener so callers (and tests) can bind port 0 and read the address. Not wired into src/main.rs.
<!-- SECTION:NOTES:END -->
