---
id: TASK-0090
title: 'TEST-15: Dispatcher integration tests in webhook and email poll with real-time sleeps'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:16'
labels:
  - code-review-rust
  - test
dependencies: []
parent_task_id: 'TASK-0156'
modified_files:
  - crates/notify/src/webhook.rs
  - crates/notify/src/email/tests.rs
priority: low
ordinal: 1000
dedup_key: 'TEST-15:crates/notify/src/webhook.rs:the_dispatcher_logs_a_non_2xx_answer_as_a_failed_send'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/webhook.rs:313-318`; `crates/notify/src/email/tests.rs:321` (`a_connection_error_is_recorded_in_the_send_history`)

**What**: Both tests start a real `Dispatcher` on `Clock::system()`, send a transition, then spin on `store.0.lock().unwrap().is_empty()` with `tokio::time::sleep` (10ms / 20ms) until a wall-clock deadline. The webhook test also backdates the transition by an hour with `Timestamp::now()` so the group is due at once.

**Why it matters**: TEST-15: a sleep-polled wait is slower than needed when it passes and fails by timeout rather than by cause when it does not. The test stores already see every `record_send`; a `Notify`/channel in the fake store gives a deterministic sync point. The two tests also duplicate a second and third in-memory `AlertStore` (`SendsOnly`) beside `dispatch/tests.rs`'s `Memory`.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The fake `AlertStore` signals `record_send` through a channel or `Notify`, and the tests await it under `tokio::time::timeout` instead of polling
- [x] #2 The fake store is shared between the webhook and email tests instead of defined twice

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.04; parent link cleared at triage so the finding can join a wave.

Fixed in wave TASK-0156: shared test-only store crate::dispatch::fake::SendHistory signals record_send via tokio Notify; SendHistory::first awaits it under tokio::time::timeout. The webhook and email tests use it; SendsOnly and the email SendHistory copies removed.

<!-- SECTION:NOTES:END -->
