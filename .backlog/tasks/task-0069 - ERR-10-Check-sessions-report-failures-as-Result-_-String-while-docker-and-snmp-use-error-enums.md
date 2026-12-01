---
id: TASK-0069
title: 'ERR-10: Check sessions report failures as Result<_, String> while docker and snmp use error enums'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:29'
labels:
  - code-review-rust
  - error-handling
dependencies: []
parent_task_id: 'TASK-0154'
modified_files:
  - crates/checks/src/tls.rs
  - crates/checks/src/sql.rs
  - crates/checks/src/redis.rs
  - crates/checks/src/mqtt.rs
  - crates/checks/src/smtp.rs
  - crates/checks/src/websocket.rs
  - crates/checks/src/ping.rs
  - crates/checks/src/http.rs
priority: low
ordinal: 1000
dedup_key: 'ERR-10:crates/checks/src/tls.rs:connect'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/tls.rs:30-34`, `crates/checks/src/tls.rs:55`, `crates/checks/src/sql.rs:79-83`, `crates/checks/src/redis.rs:56`, `crates/checks/src/redis.rs:89-93`, `crates/checks/src/redis.rs:107-110`, `crates/checks/src/redis.rs:126-130`, `crates/checks/src/mqtt.rs:92`, `crates/checks/src/mqtt.rs:120-124`, `crates/checks/src/mqtt.rs:139-144`, `crates/checks/src/mqtt.rs:170-174`, `crates/checks/src/mqtt.rs:220`, `crates/checks/src/mqtt.rs:264`, `crates/checks/src/mqtt.rs:272`, `crates/checks/src/mqtt.rs:291-295`, `crates/checks/src/mqtt.rs:305-308`, `crates/checks/src/smtp.rs:71`, `crates/checks/src/smtp.rs:113-116`, `crates/checks/src/smtp.rs:125`, `crates/checks/src/smtp.rs:141-145`, `crates/checks/src/smtp.rs:152-155`, `crates/checks/src/smtp.rs:166`, `crates/checks/src/smtp.rs:198-201`, `crates/checks/src/websocket.rs:89`, `crates/checks/src/websocket.rs:104-108`, `crates/checks/src/websocket.rs:134`, `crates/checks/src/websocket.rs:175`, `crates/checks/src/websocket.rs:207`, `crates/checks/src/ping.rs:90`, `crates/checks/src/http.rs:58`, `crates/checks/src/http.rs:84`, `crates/checks/src/http.rs:125`

**What**: Every crate-private fallible function in these modules returns `Result<T, String>`, the string being the down reason. `docker.rs` and `snmp.rs` in the same crate instead define a small `Error` enum with a `Display` impl and format the reason once at the top. The functions are all private and the string is the user-facing reason, so this is the mildest form of the rule.

**Why it matters**: With strings, callers cannot branch on what failed. The cost shows where a caller needs to: `mqtt::run` threads a `Progress { subscribed }` side channel through the session to tell a "no message" timeout from a connect timeout, `sql::finish` and the per-check timeouts cannot tell a connect failure from a protocol failure, and the reason wording is assembled at every `map_err` site rather than in one `Display` impl.

<!-- scan confidence: candidates to inspect -->
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Each check module (or the crate) has an error enum whose Display renders the down reason, as docker.rs and snmp.rs already do, and the session functions return it instead of String
- [x] #2 The reason strings asserted by the existing tests are unchanged
- [x] #3 If the team decides String reasons are the intended design for these private functions, that decision is recorded in crates/checks (scoped AGENTS.md or the lib.rs module docs) and this task is closed as declined

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.02; parent link cleared at triage so the finding can join a wave.

Each module now has an error enum with a Display rendering the down reason: tls::Error, endpoint::{UrlError, ConnectError}, sql::Error, redis::Error, mqtt::Error, smtp::Error, websocket::Error, http::{HeaderError, Error}, ping::ResolveError. Test-asserted reason strings are unchanged (tests compare to_string()). AC#3 (record a decision to keep String) did not apply: enums were adopted, so it is checked as moot. Only the test-only container.rs helper still returns Result<String, String>.

<!-- SECTION:NOTES:END -->
