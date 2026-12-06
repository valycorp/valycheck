---
id: TASK-0277
title: 'TEST-6: WebSocket check''s 1 MiB message cap has no test'
status: Done
assignee: []
created_date: '2026-12-05 20:12'
updated_date: '2026-12-06 09:49'
labels:
  - code-review-rust
  - test
dependencies: []
parent_task_id: 'TASK-0302'
modified_files:
  - crates/checks/src/websocket.rs
priority: low
ordinal: 1000
dedup_key: 'TEST-6:crates/checks/src/websocket.rs:exchange'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/websocket.rs:118-119` (`exchange`, `WebSocketConfig::default().max_message_size(Some(MAX_BODY)).max_frame_size(Some(MAX_BODY))`)

**What**: The WebSocket check caps messages and frames at 1 MiB so a server cannot make it read an unbounded reply. No test sends a message over the cap, so the `Error::Read` path for an oversized message is never produced; `/echo` only ever echoes the check's own short text and `/hello` sends a short binary.

**Why it matters**: `expect` matches against the reply text, so the cap is the bound on what a monitored server can push into memory. If the config were dropped or the limit raised by mistake, nothing would fail. A route that sends a text over `MAX_BODY` (or an `/echo` of a large `send`) makes the check down with `reading the reply failed: ..`.

**Note**: axum's server-side `WebSocket` has its own default limits (64 MiB), well above 1 MiB, so the fixture can send an oversized message without extra setup.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A test has the server send a message larger than `MAX_BODY` (as a greeting, or as the echo of a large `send`) and asserts the check is down with a reason that starts with `reading the reply failed:`
- [x] #2 A test covers the broker closing the connection between the check's packets (`Send` or `Read`) and asserts the reason
- [x] #3 The TLS tests of smtp, redis, mqtt, websocket and http pass with unchanged expectations

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
AC #2 names the MQTT broker's Send/Read arms (copied from TASK-0275); read for WebSocket as the server dropping the connection mid-exchange: a_dropped_connection_is_down asserts the Error::Read reason (reading the reply failed: ..). The cap test also pins the boundary: a message of exactly MAX_BODY is up.
<!-- SECTION:NOTES:END -->
