---
id: TASK-0045
title: 'checks: WebSocket'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-30 18:27'
labels:
  - phase-4
  - checks
dependencies:
  - TASK-0018
  - TASK-0020
parent_task_id: 'TASK-0005'
modified_files: []
priority: low
ordinal: 1000
dedup_key: 'plan-p4-ws'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Upgrade handshake + optional send/expect (tokio-tungstenite, rustls). Adding a kind touches: core `Check` variant + serde, `checks::run`, form fields in the monitor editor (if p2-crud landed), metrics `kind` label.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Fixture axum WS server test

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
WebSocket check via tokio-tungstenite 0.29 (handshake feature only) over a TCP or tokio-rustls/ring stream opened by valycheck (see PLAN.md Decisions 2026-11-30). Unit tests run the check against an axum WebSocket fixture (ws:// and wss:// with a self-signed certificate); e2e websocket_monitors runs the binary against an axum fixture (up/down/flapping/slow/retries).
<!-- SECTION:NOTES:END -->
