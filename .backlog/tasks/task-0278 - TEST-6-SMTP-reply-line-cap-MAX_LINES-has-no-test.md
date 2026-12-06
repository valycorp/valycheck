---
id: TASK-0278
title: 'TEST-6: SMTP reply line cap (MAX_LINES) has no test'
status: Done
assignee: []
created_date: '2026-12-05 20:12'
updated_date: '2026-12-06 09:51'
labels:
  - code-review-rust
  - test
dependencies: []
parent_task_id: 'TASK-0302'
modified_files:
  - crates/checks/src/smtp.rs
priority: low
ordinal: 1000
dedup_key: 'TEST-6:crates/checks/src/smtp.rs:read_reply'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/smtp.rs:276-279` (`read_reply`), the limit at `:42`

**What**: `read_reply` stops a reply at `MAX_LINES` (100) lines and returns `Error::TooLong`. No fixture sends that many: the longest greeting in the tests has two lines (`a_multi_line_greeting_is_one_reply`), so `TooLong` is never produced. `Error::Send` (`smtp.rs:220-231`) is likewise untested.

**Why it matters**: The line cap is what stops a server that never ends its multiline reply from keeping the check reading until the timeout. A regression that dropped the check, or compared against the wrong constant, would not fail any test. `Fixture::greeting` is a `&'static str`, so a greeting of 101 `220-` lines is built once and passed through a non-`const` fixture value.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A test serves a greeting with more than `MAX_LINES` lines and asserts the check is down with the reason `the greeting is longer than 100 lines`
- [x] #2 A test covers the broker closing the connection between the check's packets (`Send` or `Read`) and asserts the reason
- [x] #3 The TLS tests of smtp, redis, mqtt, websocket and http pass with unchanged expectations

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
AC #2 names the MQTT broker's Send/Read arms (copied from TASK-0275); read for SMTP as the server resetting the connection between the check's commands: a_server_resetting_the_connection_after_ehlo_is_down asserts the Error::Read reason (reading the EHLO reply failed: ..). The line-cap test also pins the boundary: a greeting of exactly MAX_LINES lines is up.
<!-- SECTION:NOTES:END -->
