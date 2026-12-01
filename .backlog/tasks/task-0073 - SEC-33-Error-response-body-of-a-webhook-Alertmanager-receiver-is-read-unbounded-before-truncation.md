---
id: TASK-0073
title: 'SEC-33: Error-response body of a webhook/Alertmanager receiver is read unbounded before truncation'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:39'
labels:
  - code-review-rust
  - sec
dependencies: []
parent_task_id: 'TASK-0157'
modified_files:
  - crates/notify/src/http.rs
priority: medium
ordinal: 1000
dedup_key: 'SEC-33:crates/notify/src/http.rs:judge'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/http.rs:121`

**What**: `judge` calls `response.text().await` on every non-2xx response and only afterwards keeps the first `ERROR_BODY_CHARS` (256) characters. The whole body is buffered in memory first. Nothing caps it but the per-request timeout, which the operator can set to any `Interval`.

**Why it matters**: SEC-33 (unbounded read of an HTTP body). The remote endpoint is not under valycheck's control: a misbehaving or hostile receiver (or whatever answers at that URL) can return an arbitrarily large error body, and with retries it is read up to `Retries::MAX + 1` times per notification. On the small hosts a self-hosted monitor runs on, that is a memory-exhaustion path in the one task that sends all notifications. Reading the body also holds the serial dispatcher for as long as the peer keeps dripping bytes within the timeout.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The error body is read through a bounded reader (e.g. `Response::chunk()` loop or `bytes_stream` stopped at a small byte cap) so at most a fixed number of bytes is buffered
- [x] #2 A test serves an error body much larger than the cap and asserts the message is truncated and the read stops early

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.04; parent link cleared at triage so the finding can join a wave.

Wave TASK-0157: http::judge reads the error body through Response::chunk() up to ERROR_BODY_BYTES (4 x 256), then keeps 256 chars. Test serves an endless 500 body over raw TCP and asserts the truncated message arrives.

<!-- SECTION:NOTES:END -->
