---
id: TASK-0269
title: 'READ-6: Four checks carry the TLS certificate expiry out of a session four different ways, and SMTP loses it on failure'
status: Done
assignee: []
created_date: '2026-12-05 20:11'
updated_date: '2026-12-06 09:19'
labels:
  - code-review-rust
  - readability
dependencies: []
parent_task_id: 'TASK-0302'
modified_files:
  - crates/checks/src/redis.rs
  - crates/checks/src/websocket.rs
  - crates/checks/src/mqtt.rs
  - crates/checks/src/smtp.rs
  - crates/checks/src/lib.rs
priority: low
ordinal: 1000
dedup_key: 'READ-6:crates/checks/src/redis.rs:run'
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
- [x] #1 redis, websocket, mqtt and smtp carry the certificate expiry out of a session through one shared mechanism in `crates/checks/src/lib.rs` rather than four local ones, and the out-parameter form (`&mut Option<Timestamp>` in `redis::session`, the `&mut Progress` in `mqtt::session`) is gone or justified by a comment that says why a return value cannot work
- [x] #2 An SMTP check that fails after the TLS handshake (for example an `EHLO` the server refuses over implicit TLS) reports the certificate's expiry in its outcome, as the redis, mqtt and websocket checks do, and a test pins it
- [x] #3 The existing expiry tests (`rediss_follows_the_tls_policy_and_records_the_expiry`, `mqtts_keeps_the_certificate_expiry_when_the_broker_refuses`, `wss_reports_the_certificate_and_follows_the_tls_policy`) pass with unchanged expectations

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Wave TASK-0302: added `Certificate` to the crate root. Redis, MQTT and WebSocket hand `&mut Certificate` to their session and report it with `Certificate::reported_by`; SMTP does the same and keeps the expiry when its session fails after the handshake (pinned by `implicit_tls_keeps_the_certificate_expiry_when_ehlo_is_refused`). MQTT's session still takes `&mut Progress`; its `certificate` field is a `Certificate`, and the type's doc comment says why the expiry is recorded rather than returned (the deadline can drop the session's future). `ops test` and `ops verify` pass in the wave worktree.
<!-- SECTION:NOTES:END -->
