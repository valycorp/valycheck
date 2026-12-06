---
id: TASK-0274
title: 'TEST-4: The self-signed TLS test fixture is built in four places, with two NOT_AFTER constants'
status: Done
assignee: []
created_date: '2026-12-05 20:12'
updated_date: '2026-12-06 09:48'
labels:
  - code-review-rust
  - test
dependencies: []
parent_task_id: 'TASK-0302'
modified_files:
  - crates/checks/src/tls.rs
  - crates/checks/src/http.rs
  - crates/checks/src/redis.rs
  - crates/checks/src/mqtt.rs
  - crates/checks/src/websocket.rs
  - crates/checks/src/smtp.rs
priority: low
ordinal: 1000
dedup_key: 'TEST-4:crates/checks/src/http.rs:serve_tls_app'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/tls.rs:166-187` (`NOT_AFTER`, `acceptor`), `crates/checks/src/http.rs:658-690` (`NOT_AFTER`, `serve_tls_app`), `crates/checks/src/redis.rs:242-255` (`tls_server`), `crates/checks/src/mqtt.rs:428-442` (`tls_broker`), `crates/checks/src/smtp.rs:371-378` (`serve`, implicit-TLS arm)

**What**: The self-signed TLS fixture is set up in four places:
- `tls::tests::acceptor` and `http::tests::serve_tls_app` each build the same certificate (rcgen params for `127.0.0.1`, `not_after` = 2 January 2100) and the same `ServerConfig` in the same nine lines (`tls.rs:172-186`, `http.rs:670-684`).
- The fixture date is declared twice, as two different types: `tls::tests::NOT_AFTER: &str = "2100-01-02T00:00:00Z"` and `http::tests::NOT_AFTER: (i32, u8, u8) = (2100, 1, 2)`. Four test modules then parse or unpack their own copy into a `Timestamp` (`redis.rs:407`, `mqtt.rs:462`, `smtp.rs:459`, `websocket.rs:443-444`, `http.rs:703`).
- `redis::tests::tls_server` and `mqtt::tests::tls_broker` are the same eleven lines (bind, accept once, `acceptor().accept`, answer or yield nothing on a failed handshake).

**Why it matters**: Test helpers have a higher duplication tolerance than production code, and these tests are not redundant in what they verify. The cost here is maintenance rather than correctness: moving the fixture's date means editing six files, and a mismatch between the two `NOT_AFTER`s would only show up as a wrong expiry in whichever test still uses the old one. `serve_tls_app` can call `tls::tests::acceptor()`, one `NOT_AFTER` can serve both modules, and the accept-once TLS listener can be one helper in `tls::tests`.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The fixture's `ServerConfig` and certificate are built in one place (`tls::tests`), and `http::tests::serve_tls_app` uses it instead of repeating the rcgen and `ServerConfig` setup
- [x] #2 The fixture date is declared once; `http::tests::NOT_AFTER` and `tls::tests::NOT_AFTER` are not both kept
- [x] #3 The TLS tests of smtp, redis, mqtt, websocket and http pass with unchanged expectations

<!-- AC:END -->
