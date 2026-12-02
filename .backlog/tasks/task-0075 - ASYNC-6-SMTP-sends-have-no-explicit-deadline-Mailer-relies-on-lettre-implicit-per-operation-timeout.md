---
id: TASK-0075
title: 'ASYNC-6: SMTP sends have no explicit deadline; Mailer relies on lettre implicit per-operation timeout'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:16'
labels:
  - code-review-rust
  - async
dependencies: []
parent_task_id: 'TASK-0156'
modified_files:
  - crates/notify/src/email.rs
  - crates/notify/src/receiver.rs
priority: low
ordinal: 1000
dedup_key: 'ASYNC-6:crates/notify/src/email.rs:Mailer::with_env'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/email.rs:180` (transport built), `:215` (`transport.send`)

**What**: The webhook and Alertmanager receivers take a `timeout` (default `DEFAULT_TIMEOUT` 10s) applied per attempt. The SMTP transport is built with no `.timeout(...)` call and `Mailer::send` is not wrapped in `tokio::time::timeout`, so the only bound is whatever lettre defaults to per network operation (connect, each command, data). A server that answers each step just inside that default keeps one send going for a multiple of it. `[smtp]` and `EmailReceiver` expose no timeout setting.

**Why it matters**: ASYNC-6. Sends run one at a time in the dispatcher task (module doc of `dispatch.rs`), so a slow SMTP server delays every other receiver's notifications, and the bound is an undocumented dependency default that can change on a lettre upgrade.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 An SMTP send has an explicit overall deadline (named const default, optionally configurable in `[smtp]`), reported as a distinct timeout error
- [x] #2 A test with a fake SMTP server that never answers asserts the send fails at the deadline

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.04; parent link cleared at triage so the finding can join a wave.

Fixed in wave TASK-0156: DEFAULT_SMTP_TIMEOUT (30s), optional `timeout` in [smtp] (Smtp::timeout), Mailer::send wraps the transport send in tokio::time::timeout and reports "SMTP host:port: timed out after <d>". Documented in examples/valycheck.toml. Test: email::tests::a_server_that_never_answers_fails_the_send_at_the_deadline.

<!-- SECTION:NOTES:END -->
